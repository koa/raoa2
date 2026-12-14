use crate::{
    components::image::Image,
    data::{storage::AlbumEntry, DataAccess, DataAccessError, DataFetchMessage},
    error::FrontendError,
    pages::app::{params::FilterParams, routing::AppRoute},
    utils::swiper::Swiper,
};
use log::error;
use patternfly_yew::prelude::{Button, ButtonVariant, Icon};
use std::ops::Deref;
use std::{cmp::Ordering, rc::Rc};
use tokio_stream::StreamExt;
use wasm_bindgen::{closure::Closure, JsCast};
use web_sys::{Event, HtmlElement};
use yew::{
    html, html::Scope, html_nested, platform::spawn_local, virtual_dom::VNode, Callback, Component,
    Context, Html, NodeRef, Properties,
};
use yew_nested_router::prelude::RouterContext;

pub struct SingleEntry {
    album_id: Box<str>,
    entry_id: Box<str>,
    image_slider_ref: NodeRef,
    video_root_ref: NodeRef,
    swiper: Option<Swiper>,
    slide_change_listener: Option<Closure<dyn Fn(Event)>>,
    processing_state: ProcessingState,
    entries_of_album: Box<[AlbumEntry]>,
    /// tag changes that wait for "Speichern" in the grid: shown here as well
    pending: std::collections::HashMap<String, crate::data::storage::PendingKeyword>,
    prev_entry: Option<AlbumEntry>,
    entry: Option<AlbumEntry>,
    next_entry: Option<AlbumEntry>,
    router_context: Option<RouterContext<AppRoute>>,
    /// whether the entry is among the photos of the presentation
    in_diashow: bool,
}
#[derive(Debug, Default)]
enum ProcessingState {
    #[default]
    None,
    FetchingInfinite,
    Progress(f64),
    Error(DataAccessError),
}
#[derive(Debug, Default)]
pub enum SingleEntryMessage {
    #[default]
    Noop,
    OnSlideChange(Event),
    UpdateDataFetch(DataFetchMessage<Box<[AlbumEntry]>>),
    PendingLoaded(Vec<crate::data::storage::PendingKeyword>),
    ActivateEntry(Box<str>),
    SlidePrev,
    SlideNext,
    /// (entry id, whether it is in the presentation)
    DiashowState(Box<str>, bool),
    ToggleDiashow,
    /// show the photo in the presentation windows now
    ShowNow,
}
#[derive(Properties, PartialEq, Debug)]
pub struct SingleEntryProps {
    pub album_id: String,
    pub entry_id: String,
    #[prop_or_default]
    pub filter: FilterParams,
}

impl Component for SingleEntry {
    type Message = SingleEntryMessage;
    type Properties = SingleEntryProps;

    fn create(ctx: &Context<Self>) -> Self {
        let props = ctx.props();
        let router_context = ctx
            .link()
            .context::<RouterContext<AppRoute>>(Callback::from(|_| {}))
            .map(|(c, _)| c);
        Self {
            album_id: props.album_id.clone().into_boxed_str(),
            entry_id: props.entry_id.clone().into_boxed_str(),
            image_slider_ref: Default::default(),
            video_root_ref: Default::default(),
            swiper: None,
            slide_change_listener: None,
            processing_state: Default::default(),
            entries_of_album: Box::new([]),
            pending: Default::default(),
            prev_entry: None,
            entry: None,
            next_entry: None,
            router_context,
            in_diashow: false,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            SingleEntryMessage::SlideNext => {
                if let Some(swiper) = &self.swiper {
                    swiper.slide_next();
                }
                false
            }
            SingleEntryMessage::SlidePrev => {
                if let Some(swiper) = &self.swiper {
                    swiper.slide_prev();
                }
                false
            }
            SingleEntryMessage::OnSlideChange(_) => {
                // after the transition: the slides get their new neighbours and the middle one is shown again
                if let Some(swiper) = &self.swiper {
                    let replacement = match swiper.active_index() {
                        0 => Some(self.prev_entry.as_ref()),
                        2 => Some(self.next_entry.as_ref()),
                        _ => None,
                    };
                    match replacement {
                        Some(Some(entry)) => {
                            let entry_id = entry.entry_id.to_string().into_boxed_str();
                            ctx.link()
                                .send_message(SingleEntryMessage::ActivateEntry(entry_id));
                        }
                        // empty slide at the end of the album: back to the entry
                        Some(None) => swiper.slide_to(1),
                        None => {}
                    }
                }
                false
            }
            SingleEntryMessage::PendingLoaded(list) => {
                self.pending = list.into_iter().map(|p| (p.key.clone(), p)).collect();
                false
            }
            SingleEntryMessage::UpdateDataFetch(fetch_update) => match fetch_update {
                DataFetchMessage::Data(data) => {
                    let mut data = crate::pending::apply(&data, &self.pending).into_boxed_slice();
                    data.sort_by(|e1, e2| {
                        let create_compare = Option::cmp(&e1.created, &e2.created);
                        if create_compare != Ordering::Equal {
                            return create_compare;
                        }
                        e1.name.cmp(&e2.name)
                    });
                    let filter = &ctx.props().filter;
                    let filtered = filter.apply(&data);
                    // an entry that the filter hides (an address from outside) is shown within all entries
                    self.entries_of_album = if filtered.iter().any(|e| *e.entry_id == *self.entry_id) {
                        filtered.into_boxed_slice()
                    } else {
                        data
                    };
                    self.processing_state = ProcessingState::None;
                    ctx.link()
                        .send_message(SingleEntryMessage::ActivateEntry(self.entry_id.clone()));
                    false
                }
                DataFetchMessage::Progress(p) => {
                    self.processing_state = ProcessingState::Progress(p);
                    true
                }
                DataFetchMessage::Error(error) => {
                    self.processing_state = ProcessingState::Error(error);
                    true
                }
            },
            SingleEntryMessage::ActivateEntry(entry_id) => {
                if self.entry_id == entry_id && self.entry.is_some() {
                    false
                } else {
                    let mut prev_entry = None;
                    let mut last_found = false;
                    self.prev_entry = None;
                    self.next_entry = None;
                    for entry in &self.entries_of_album {
                        if last_found {
                            self.next_entry = Some(entry.clone());
                            break;
                        }
                        if entry.entry_id == entry_id {
                            self.prev_entry = Option::<&_>::cloned(prev_entry);
                            self.entry = Some(entry.clone());
                            last_found = true;
                        } else {
                            prev_entry = Some(entry);
                        }
                    }
                    self.entry_id = entry_id;
                    self.in_diashow = false;
                    if let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) {
                        let scope = ctx.link().clone();
                        let key = (self.album_id.to_string(), self.entry_id.to_string());
                        spawn_local(async move {
                            if let Ok(list) = access.diashow().await {
                                let state = list.contains(&key);
                                scope.send_message(SingleEntryMessage::DiashowState(key.1.into_boxed_str(), state));
                            }
                        });
                    }
                    let target = AppRoute::entry(
                        self.album_id.to_string(),
                        self.entry_id.to_string(),
                        ctx.props().filter.clone(),
                    );
                    if let Some(mut router_context) = self.router_context.clone() {
                        router_context.replace(target.clone());
                    }
                    true
                }
            }
            SingleEntryMessage::DiashowState(entry_id, state) => {
                if entry_id == self.entry_id && self.in_diashow != state {
                    self.in_diashow = state;
                    true
                } else {
                    false
                }
            }
            SingleEntryMessage::ToggleDiashow => {
                let target = !self.in_diashow;
                self.in_diashow = target;
                let key = vec![(self.album_id.to_string(), self.entry_id.to_string())];
                if let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) {
                    spawn_local(async move {
                        let result = if target { access.add_diashow(&key).await } else { access.remove_diashow(&key).await };
                        if let Err(e) = result {
                            error!("Cannot change the presentation: {e}");
                        }
                    });
                }
                true
            }
            SingleEntryMessage::ShowNow => {
                crate::pages::presentation::show(&self.album_id, &self.entry_id);
                false
            }
            SingleEntryMessage::Noop => false,
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let image_slider_ref = self.image_slider_ref.clone();
        let video_root_ref = self.video_root_ref.clone();
        let onclick_next = ctx.link().callback(|_| SingleEntryMessage::SlideNext);
        let onclick_previous = ctx.link().callback(|_| SingleEntryMessage::SlidePrev);
        let buttons = self
            .entry
            .as_ref()
            .map(|entry| {
                [
                    entry.created.as_ref().map(|timestamp| {
                        crate::utils::locale::time(timestamp.as_ref().timestamp_millis()).into_boxed_str()
                    }),
                    entry.camera_model.clone(),
                    entry.exposure_time.map(|time| {
                        if time > 0 && time < 1_000_000_000 {
                            let fraction = 1_000_000_000f64 / time as f64;
                            format!("1/{fraction:.0}s").into_boxed_str()
                        } else {
                            let seconds = time as f64 / 1_000_000_000f64;
                            format!("{seconds:.1}s").into_boxed_str()
                        }
                    }),
                    entry
                        .iso_speed_ratings
                        .map(|iso| format!("ISO {iso}").into_boxed_str()),
                    entry
                        .focal_length_35
                        .map(|length| format!("{length}mm").into_boxed_str()),
                ]
                .into_iter()
                .flatten()
                .chain(entry.keywords.iter().cloned())
                .map(|str| html!(<div class="over-image">{str.as_ref()}</div>))
                .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        html! {
            <div class="image" ref={video_root_ref}>
                <swiper-container ref={image_slider_ref} init="true">
                    <swiper-slide>{render_entry(&self.prev_entry)}</swiper-slide>
                    <swiper-slide>
                        <div class="swiper-zoom-container">
                            {render_entry(&self.entry)}
                        </div>
                    </swiper-slide>
                    <swiper-slide>{render_entry(&self.next_entry)}</swiper-slide>
                </swiper-container>
                <div class="overlay">
                    <div class="right">
                        <Button class="over-image" variant={ButtonVariant::Plain} onclick={onclick_next} aria_label="Nächstes Foto" icon={Icon::AngleRight.as_html()}/>
                    </div>
                    <div class="left">
                        <Button class="over-image" variant={ButtonVariant::Plain} onclick={onclick_previous} aria_label="Vorheriges Foto" icon={Icon::AngleLeft.as_html()}/>
                    </div>
                    <div class="bottom">
                        <div>
                            <Button class="over-image" variant={ButtonVariant::Plain} onclick={ctx.link().callback(|_| SingleEntryMessage::ToggleDiashow)}
                                label={if self.in_diashow { "Aus Präsentation entfernen" } else { "Zur Präsentation" }}/>
                            <Button class="over-image" variant={ButtonVariant::Plain} onclick={ctx.link().callback(|_| SingleEntryMessage::ShowNow)}
                                label="Jetzt zeigen"/>
                        </div>
                        <div>{buttons}</div>
                    </div>
                </div>
            </div>
        }
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if !first_render {
            // the slides hold the new neighbours now: show the middle one again, without animation
            if let Some(swiper) = &self.swiper {
                swiper.update();
                if swiper.active_index() != 1 {
                    swiper.jump_to(1);
                }
            }
        }
        if first_render {
            if let Some(node) = self.image_slider_ref.cast::<HtmlElement>() {
                let scope = ctx.link();
                let slide_change =
                    scope.callback(SingleEntryMessage::OnSlideChange);
                let listener = Closure::<dyn Fn(Event)>::wrap(Box::new(move |e: Event| {
                    slide_change.emit(e)
                }));

                node.add_event_listener_with_callback(
                    "swiperslidechangetransitionend",
                    listener.as_ref().unchecked_ref(),
                )
                .unwrap();

                self.slide_change_listener = Some(listener);
                let swiper = Swiper::new(node);
                match swiper {
                    Ok(swiper) => {
                        swiper.set_active_index(1);
                        swiper.enable_zoom();
                        self.swiper = Some(swiper);
                    }
                    Err(e) => {
                        error!("Cannot initialize swiper {e}");
                    }
                }
                let id = self.album_id.clone();
                let scope = scope.clone();
                spawn_local(async move {
                    if let Err(e) = fetch_album_content(&scope, &id).await {
                        error!("Cannot get album list: {e}");
                    }
                });
            }
        }
    }
}

fn render_entry(option: &Option<AlbumEntry>) -> Option<VNode> {
    option
        .as_ref()
        .cloned()
        .map(|entry| html!(<Image {entry}/>))
}
async fn fetch_album_content(scope: &Scope<SingleEntry>, id: &str) -> Result<(), FrontendError> {
    let (access, _) = scope
        .context::<Rc<DataAccess>>(Default::default())
        .expect("Context missing");
    if let Ok(list) = access.pending_keywords(id).await {
        scope.send_message(SingleEntryMessage::PendingLoaded(list));
    }
    let mut album_stream = access.fetch_album_content_interactive(id);
    while let Some(msg) = album_stream.next().await {
        scope.send_message(SingleEntryMessage::UpdateDataFetch(msg));
    }
    Ok(())
}
