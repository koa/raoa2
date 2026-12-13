use crate::{
    components::image::Image,
    data::{storage::AlbumEntry, DataAccess, DataAccessError, DataFetchMessage},
    error::FrontendError,
    pages::{
        app::routing::AppRoute,
        single_album::layout::{Item, Layout, HEIGHT_SCALE},
    },
};
use chrono::Locale;
use gloo::events::EventListener;
use log::error;
use patternfly_yew::prelude::{Progress, Spinner};
use std::{cmp::Ordering, ops::Range, rc::Rc};
use tokio_stream::StreamExt;
use web_sys::{window, HtmlElement};
use yew::{
    function_component, html, html::Scope, platform::spawn_local, Component, Context, Html,
    NodeRef, Properties,
};

type EntryList = Rc<Box<[AlbumEntry]>>;

pub struct SingleAlbum {
    id: Box<str>,
    entries: EntryList,
    layout: Layout,
    /// the items that are rendered, the rest is replaced by spacers
    range: Range<usize>,
    processing: ProcessingState,
    list_ref: NodeRef,
    scroll_top: i32,
    _resize: Option<EventListener>,
}
#[derive(Debug, Default)]
enum ProcessingState {
    #[default]
    None,
    FetchingInfinite,
    Progress(f64),
    Error(DataAccessError),
}
#[derive(Debug)]
pub enum SingleAlbumMessage {
    StartProgress,
    FinishProgress,
    EntryList(EntryList),
    UpdateProgress(f64),
    DataError(DataAccessError),
    /// the window was resized or the list moved: check which items are visible
    Recheck,
}
#[derive(PartialEq, Properties)]
pub struct SingleAlbumProps {
    pub id: String,
    pub top: i32,
    pub height: i32,
    pub scroll_top: i32,
}

mod layout;

/// Number of items to render as long as the list cannot be measured yet.
const FALLBACK_ITEMS: usize = 40;

impl SingleAlbum {
    /// Calculates the items to render from the position of the list on the screen.
    /// Returns whether the range changed.
    fn recheck(&mut self) -> bool {
        let range = self.visible_range();
        if range == self.range {
            false
        } else {
            self.range = range;
            true
        }
    }
    fn visible_range(&self) -> Range<usize> {
        let measured = self.list_ref.cast::<HtmlElement>().and_then(|list| {
            let width = list.client_width() as f64;
            let view_height = window()?.inner_height().ok()?.as_f64()?;
            (width > 0.0).then(|| (width, list.get_bounding_client_rect().top(), view_height))
        });
        match measured {
            Some((width, top, view_height)) => self.layout.visible(width, top, view_height),
            None => 0..self.layout.items().len().min(FALLBACK_ITEMS),
        }
    }
}

impl Component for SingleAlbum {
    type Message = SingleAlbumMessage;
    type Properties = SingleAlbumProps;

    fn create(ctx: &Context<Self>) -> Self {
        let props = ctx.props();
        let link = ctx.link().clone();
        let resize = window().map(|w| {
            EventListener::new(&w, "resize", move |_| {
                link.send_message(SingleAlbumMessage::Recheck)
            })
        });
        Self {
            id: props.id.clone().into_boxed_str(),
            entries: Rc::new(Box::new([])),
            layout: Layout::default(),
            range: 0..0,
            processing: Default::default(),
            list_ref: Default::default(),
            scroll_top: props.scroll_top,
            _resize: resize,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            SingleAlbumMessage::StartProgress => {
                self.processing = ProcessingState::FetchingInfinite;
                true
            }
            SingleAlbumMessage::FinishProgress => match &self.processing {
                ProcessingState::None
                | ProcessingState::FetchingInfinite
                | ProcessingState::Progress(_) => {
                    self.processing = ProcessingState::None;
                    true
                }
                ProcessingState::Error(_) => false,
            },
            SingleAlbumMessage::EntryList(entries) => {
                if self.entries == entries {
                    false
                } else {
                    self.layout = Layout::new(&entries);
                    self.entries = entries;
                    self.recheck();
                    true
                }
            }
            SingleAlbumMessage::UpdateProgress(p) => {
                self.processing = ProcessingState::Progress(p);
                true
            }
            SingleAlbumMessage::DataError(e) => {
                self.processing = ProcessingState::Error(e);
                true
            }
            SingleAlbumMessage::Recheck => self.recheck(),
        }
    }

    fn changed(&mut self, ctx: &Context<Self>, _old_props: &Self::Properties) -> bool {
        let scroll_top = ctx.props().scroll_top;
        if self.scroll_top != scroll_top {
            self.scroll_top = scroll_top;
            // only a change of the visible items needs a new rendering, not every scrolled pixel
            self.recheck()
        } else {
            false
        }
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        let indicator = match &self.processing {
            ProcessingState::None => html! {},
            ProcessingState::FetchingInfinite => html! {<Spinner/>},
            ProcessingState::Progress(value) => {
                html! {<Progress description="Lade Album Inhalt" {value}/>}
            }
            ProcessingState::Error(error) => error.render_error_message(),
        };
        let end = self.layout.items().len();
        let range = self.range.start.min(end)..self.range.end.min(end);
        let before = spacer("before", self.layout.extent(0..range.start));
        let after = spacer("after", self.layout.extent(range.end..end));
        let items = self.layout.items()[range].iter().map(|item| match item {
            Item::Header(date) => html! {
                <li key={format!("day-{date}")} class="day-header">
                    {date.format_localized("%A, %-d %B, %C%y", Locale::de_CH).to_string()}
                </li>
            },
            Item::Row { start, end, height } => {
                let images: Rc<[AlbumEntry]> = self.entries[*start..*end].into();
                let key = images[0].entry_id.to_string();
                let height = *height;
                html! {<li {key}><ImageRow {images} {height}/></li>}
            }
        });
        html! {
            <div>
                {indicator}
                <ol class="image-blocks" ref={self.list_ref.clone()}>
                    {before}
                    {for items}
                    {after}
                </ol>
            </div>
        }
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render {
            let scope = ctx.link().clone();
            let id = self.id.clone();
            spawn_local(async move {
                if let Err(e) = fetch_album_content(&scope, &id).await {
                    error!("Cannot get album list: {e}");
                }
                scope.send_message(SingleAlbumMessage::FinishProgress);
            });
        }
        // Progress indicator and window size move the list: recheck, ends when the range is stable
        if self.visible_range() != self.range {
            ctx.link().send_message(SingleAlbumMessage::Recheck);
        }
    }
}

/// Placeholder for the items that are not rendered, exactly as high as they would be.
///
/// The height is a multiple of the list width (`cqw`, the list is a size container). `aspect-ratio` would be
/// simpler but is imprecise for ratios this small (several hundred pixels off over an album of 20k photos).
fn spacer(key: &'static str, (fraction, headers): (f64, u32)) -> Html {
    if fraction <= 0.0 && headers == 0 {
        return html! {};
    }
    let style = format!(
        "height: calc(100cqw * {fraction:.6} + {}px);",
        headers as f64 * layout::HEADER_PX
    );
    html! {<li {key} class="spacer" aria-hidden="true" {style}></li>}
}

async fn fetch_album_content(scope: &Scope<SingleAlbum>, id: &str) -> Result<(), FrontendError> {
    let (access, _) = scope
        .context::<Rc<DataAccess>>(Default::default())
        .expect("Context missing");
    let mut album_stream = access.fetch_album_content_interactive(id);

    while let Some(msg) = album_stream.next().await {
        match msg {
            DataFetchMessage::Data(mut data) => {
                data.sort_by(|e1, e2| {
                    let create_compare = Option::cmp(&e1.created, &e2.created);
                    if create_compare != Ordering::Equal {
                        return create_compare;
                    }
                    e1.name.cmp(&e2.name)
                });
                scope.send_message(SingleAlbumMessage::EntryList(Rc::new(data)));
            }
            DataFetchMessage::Progress(p) => {
                scope.send_message(SingleAlbumMessage::UpdateProgress(p))
            }
            DataFetchMessage::Error(error) => {
                scope.send_message(SingleAlbumMessage::DataError(error));
            }
        }
    }
    Ok(())
}
#[derive(Properties, PartialEq)]
struct ImageRowProps {
    images: Rc<[AlbumEntry]>,
    /// in `1 / HEIGHT_SCALE` of the width
    height: u32,
}

#[function_component]
fn ImageRow(ImageRowProps { images, height }: &ImageRowProps) -> Html {
    // a short row (end of a day) is narrower than the list, with the height of a full row
    let sum: f64 = images
        .iter()
        .map(|e| e.target_width.max(1) as f64 / e.target_height.max(1) as f64)
        .sum();
    let width = *height as f64 * sum / HEIGHT_SCALE;
    let style = if width < 0.99 {
        format!("width: {:.4}%; aspect-ratio: {sum:.6};", width * 100.0)
    } else {
        format!("aspect-ratio: {HEIGHT_SCALE}/{height};")
    };
    html!(<div class="image-row" {style}>{
        for images.iter().cloned().map(|entry|{
            let target=AppRoute::entry(entry.album_id.to_string(), entry.entry_id.to_string(), Default::default());
            html!(<Image {entry} rendered=true {target}/>)
        })
    }</div>)
}
