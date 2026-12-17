use crate::{
    data::{storage::AlbumEntry, DataAccess, MediaUrl},
    pages::app::routing::AppRoute,
};
use crate::error::FrontendError;
use log::{info, warn};
use std::time::Duration;
use yew::platform::time::sleep;

/// Tries to load a preview (the pause doubles from 0.5 s).
const RETRIES: u32 = 4;
use std::{rc::Rc, sync::Arc};
use tokio::sync::Mutex;
use web_sys::HtmlElement;
use yew::{html, platform::spawn_local, Callback, Component, Context, Html, MouseEvent, NodeRef, Properties};
use yew_nested_router::components::Link;

#[derive(Properties, PartialEq, Clone, Debug)]
pub struct ImageProps {
    pub entry: AlbumEntry,
    #[prop_or_default]
    pub rendered: bool,
    #[prop_or_default]
    pub target: Option<AppRoute>,
    /// `Some` in the selection mode: whether this entry is selected. A click toggles instead of opening the entry.
    #[prop_or_default]
    pub selected: Option<bool>,
    #[prop_or_default]
    /// the click; `true` when shift was held (extends the selection to a range)
    pub on_toggle: Option<Callback<bool>>,
}

pub struct Image {
    blob_url: Option<Arc<Mutex<MediaUrl>>>,
    length: u16,
    div_ref: NodeRef,
    entry: AlbumEntry,
    target: Option<AppRoute>,
}

#[derive(Debug)]
pub enum ImageMessage {
    SetLength(u16),
    SetDataUrl(Arc<Mutex<MediaUrl>>, u16),
    Resized,
}

impl Component for Image {
    type Message = ImageMessage;
    type Properties = ImageProps;

    fn create(ctx: &Context<Self>) -> Self {
        let props = ctx.props();
        Self {
            blob_url: None,
            length: 0,
            div_ref: Default::default(),
            entry: props.entry.clone(),
            target: props.target.clone(),
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        //info!("msg: {msg:?}");
        match msg {
            ImageMessage::SetLength(l) => {
                if l > self.length {
                    self.length = l;
                    self.blob_url = None;
                    true
                } else {
                    false
                }
            }
            ImageMessage::SetDataUrl(url, l) => {
                // a larger one than needed (the picture got smaller meanwhile) is as good
                if l >= self.length {
                    self.blob_url = Some(url);
                    true
                } else {
                    info!(
                        "Length changed from {l} to {}, ignoring outdated response",
                        self.length
                    );
                    false
                }
            }
            ImageMessage::Resized => true,
        }
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        let props = ctx.props();
        let mut modified = props.selected != old_props.selected;
        if self.entry != props.entry {
            self.entry = props.entry.clone();
            self.blob_url = None;
            modified = true;
        }
        if self.target != props.target {
            self.target.clone_from(&props.target);
            modified = true;
        }

        modified
    }
    fn view(&self, ctx: &Context<Self>) -> Html {
        let style = format!(
            "aspect-ratio: {}/{};",
            self.entry.target_width, self.entry.target_height,
        );
        let content = match self.blob_url.as_ref() {
            None => {
                html!({ &*self.entry.name })
            }
            Some(src) => {
                let src = src.blocking_lock().to_string();
                //let src = src.to_string();
                html!(<img {src}/>)
            }
        };
        let selection = ctx.props().selected;
        let content = match self.target.as_ref().filter(|_| selection.is_none()) {
            None => content,
            Some(target) => html!(<Link<AppRoute> to={target.clone()}>{content}</Link<AppRoute>>),
        };

        let div_ref = self.div_ref.clone();
        match selection {
            None => html!(<div class="image-entry" {style} ref={div_ref}>{content}</div>),
            Some(selected) => {
                let on_toggle = ctx.props().on_toggle.clone();
                let onclick = Callback::from(move |e: MouseEvent| {
                    if let Some(on_toggle) = &on_toggle {
                        on_toggle.emit(e.shift_key());
                    }
                });
                let class = if selected { "image-entry selectable selected" } else { "image-entry selectable" };
                html! {
                    <div {class} {style} ref={div_ref} {onclick} role="checkbox" aria-checked={selected.to_string()}>
                        {content}
                        <span class="check" aria-hidden="true">{if selected { "✓" } else { "" }}</span>
                    </div>
                }
            }
        }
    }

    fn rendered(&mut self, ctx: &Context<Self>, _first_render: bool) {
        let scope = ctx.link();
        let div = self
            .div_ref
            .cast::<HtmlElement>()
            .expect("div_ref not attached to div element");
        //let window = window().unwrap();
        //let window_height = window.inner_height().unwrap().as_f64().unwrap();
        let rect = div.get_bounding_client_rect();
        //let visible = rect.bottom() > 0.0 && rect.top() < window_height;
        //scope.send_message(ImageMessage::ShowImage(visible));
        //info!("Size: {}:{}", rect.width(), rect.height());
        let length = find_target_length(f64::max(rect.width(), rect.height()) as u16);
        scope.send_message(ImageMessage::SetLength(length));
        if self.blob_url.is_none() && length > 0 {
            let (access, _) = scope
                .context::<Rc<DataAccess>>(Default::default())
                .expect("Context missing");
            let entry = self.entry.clone();
            let scope = scope.clone();
            spawn_local(async move {
                // a failed request (network hiccup, Safari "Load failed") is tried again a few times; without it the
                // picture would stay empty until the row is drawn again by scrolling
                for attempt in 0..RETRIES {
                    match access.fetch_thumbnail(&entry, Some(length)).await {
                        Ok(data) => return scope.send_message(ImageMessage::SetDataUrl(data, length)),
                        Err(FrontendError::NotLoggedIn) => return,
                        Err(e) => {
                            warn!("Cannot load the preview of {} ({e}), try {}", entry.name, attempt + 1);
                            sleep(Duration::from_millis(500 << attempt)).await;
                        }
                    }
                }
            });
        }
    }
}
pub(crate) fn find_target_length(length: u16) -> u16 {
    let mut result = 25;
    while result < length {
        result <<= 1;
    }
    result
}
