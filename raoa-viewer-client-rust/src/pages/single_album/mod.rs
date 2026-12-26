use crate::{
    components::{filter_panel::FilterPanel, image::Image},
    data::{
        storage::{AlbumEntry, PendingKeyword},
        DataAccess, DataAccessError, DataFetchMessage,
    },
    error::FrontendError,
    filter::{facets, Facets},
    pages::{
        app::{
            params::{FilterParams, IdList},
            routing::{AlbumRoute, AppRoute},
        },
        single_album::layout::{Item, Layout, DEFAULT_ZOOM, HEIGHT_SCALE, ZOOM_RATIOS},
    },
    pending,
    utils::availability::{Availability, Change, Sources},
};
use competition::CompetitionMenu;
use gloo::{
    events::{EventListener, EventListenerOptions},
    storage::{LocalStorage, Storage},
};
use log::error;
use patternfly_yew::prelude::{
    Alert, AlertType, Alignment, Button, ButtonSize, ButtonType, ButtonVariant, Flex, FlexItem, FlexModifier, Progress,
    SpaceItems, Stack,
};
use std::time::Duration;
use std::{
    cell::Cell,
    cmp::Ordering,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};
use tokio_stream::StreamExt;
use wasm_bindgen::JsCast;
use web_sys::{window, HtmlElement, TouchEvent, WheelEvent};
use yew::{
    function_component, html, html::Scope, platform::spawn_local, Component, Context, Html, NodeRef, Properties,
};
use yew::{platform::time::sleep, Callback};
use yew_nested_router::prelude::RouterContext;

type EntryList = Rc<Box<[AlbumEntry]>>;

pub struct SingleAlbum {
    id: Box<str>,
    /// the entries as the server sent them
    raw_entries: EntryList,
    /// the tag changes that wait for "Speichern"
    pending: Rc<HashMap<Box<str>, PendingKeyword>>,
    /// everything the album has, with the waiting tag changes applied
    all_entries: EntryList,
    /// what passes the filter: this is shown
    entries: EntryList,
    filter: FilterParams,
    facets: Rc<Facets>,
    /// the selection mode and what is selected; the address carries it only while it is short
    select_mode: bool,
    /// entering the selection mode added an entry to the history (the back button then ends it)
    select_pushed: bool,
    /// the window to download originals: the files and whether it is the whole album
    download: Option<(Rc<[crate::download::Item]>, bool)>,
    /// the filter panel is open (laid over the grid, below the bar)
    filter_open: bool,
    /// day and time of the photo at the upper third while scrolling (gone a moment after the last scroll)
    scroll_label: Option<String>,
    label_generation: u32,
    /// the functions are folded out below the header (narrow window)
    menu_open: bool,
    /// how often the place in the header was missing when the page was drawn
    host_tries: u8,
    /// the connection of the live updates, as long as the page is open
    _live: Option<crate::utils::live::LiveAlbums>,
    selected: Rc<HashSet<Box<str>>>,
    /// answer of the last "Chromecast" button
    cast_message: Option<Result<crate::cast::Sent, crate::cast::api::CastError>>,
    /// which buttons make sense: presentation open, Chromecast connected, rights of the user
    avail: Availability,
    /// keeps `avail` up to date as long as the page is open
    _sources: Option<Sources>,
    /// the entry of the last click in the selection mode (start of a range with shift)
    last_toggled: Option<Box<str>>,
    /// a change of tags is on its way to the server
    busy: bool,
    edit_error: Option<DataAccessError>,
    tag_input: NodeRef,
    layout: Layout,
    /// the items that are rendered, the rest is replaced by spacers
    range: Range<usize>,
    processing: ProcessingState,
    list_ref: NodeRef,
    scroll_top: i32,
    /// the entry to scroll to, until it was found in the list
    focus: Option<String>,
    /// the focus that this page wrote into the address itself (not to be scrolled to again)
    written_focus: Option<String>,
    /// counts the scroll events, the address is updated when no new one came for a moment
    scroll_generation: u32,
    /// the size of the photos: index in `ZOOM_RATIOS`, remembered in the browser
    zoom: usize,
    _resize: Option<EventListener>,
    /// ctrl + wheel (also the pinch of a trackpad) and the pinch on a touch screen
    _gestures: Vec<EventListener>,
}
#[derive(Debug, Default)]
enum ProcessingState {
    #[default]
    None,
    Progress(f64),
    Error(DataAccessError),
}
#[derive(Debug)]
pub enum SingleAlbumMessage {
    /// the server reports a change of an album: read this one again when it is ours
    Live(crate::utils::live::AlbumEvent),
    FinishProgress,
    EntryList(EntryList),
    UpdateProgress(f64),
    DataError(DataAccessError),
    /// the window was resized or the list moved: check which items are visible
    Recheck,
    /// open the window to download the selection (`false`) or the whole album (`true`)
    OpenDownload(bool),
    CloseDownload,
    /// the photos bigger (`-1`) or smaller (`1`)
    Zoom(i32),
    /// no scrolling since the generation was counted: remember the position in the address
    ScrollSettled(u32),
    /// the filter panel on or off
    ToggleFilter,
    /// the functions below the header on or off
    ToggleMenu,
    /// no scrolling since the generation was counted: hide the sign
    HideLabel(u32),
    /// the header was not there yet when the page was drawn: draw again
    HostReady,
    /// the selection mode on or off
    SelectMode(bool),
    /// (entry id, shift held)
    Toggle(Box<str>, bool),
    /// everything that the filter shows
    SelectAll,
    SelectNone,
    /// add (`true`) or remove a tag on all selected entries (collected, not sent)
    ChangeTag(Box<str>, bool),
    /// set (`true`) or take away the star of the selected entries
    Star(bool),
    PendingLoaded(Box<[PendingKeyword]>),
    /// "Speichern" / "Abbrechen"
    SavePending,
    CancelPending,
    /// the selected photos into the presentation (`true`) or out of it
    Diashow(bool),
    /// the selected photos to the Chromecast
    CastSend(crate::cast::SendMode),
    CastDone(Result<crate::cast::Sent, crate::cast::api::CastError>),
    /// a presentation window, a Chromecast or a right appeared or went away
    Available(Change),
    /// result of storing or saving
    PendingDone(Result<Box<[AlbumEntry]>, DataAccessError>),
}
#[derive(PartialEq, Properties)]
pub struct SingleAlbumProps {
    pub id: String,
    pub top: i32,
    pub height: i32,
    pub scroll_top: i32,
    /// scroll to this entry when the list is there
    #[prop_or_default]
    pub focus: Option<String>,
    #[prop_or_default]
    pub filter: FilterParams,
    /// selection mode (`select` in the address)
    #[prop_or_default]
    pub select: Option<IdList>,
}

mod competition;
pub(crate) mod layout;

/// localStorage: the size of the photos in the grid
pub(crate) const ZOOM_KEY: &str = "raoa.zoom";

/// Zoom of the grid with the hands: ctrl + wheel (a pinch on a trackpad arrives like that) and the pinch of two
/// fingers on a touch screen. The page would zoom itself otherwise.
fn gestures(link: yew::html::Scope<SingleAlbum>) -> Vec<EventListener> {
    let Some(window) = window() else { return Vec::new() };
    let mut listeners = Vec::new();
    let wheel_sum = Rc::new(Cell::new(0.0_f64));
    {
        let link = link.clone();
        listeners.push(EventListener::new_with_options(
            &window,
            "wheel",
            EventListenerOptions::enable_prevent_default(),
            move |event| {
                let Some(event) = event.dyn_ref::<WheelEvent>() else {
                    return;
                };
                if !event.ctrl_key() {
                    return;
                }
                event.prevent_default();
                wheel_sum.set(wheel_sum.get() + event.delta_y());
                if wheel_sum.get().abs() >= 40.0 {
                    // wheel up (negative) = closer = bigger photos
                    link.send_message(SingleAlbumMessage::Zoom(wheel_sum.get().signum() as i32));
                    wheel_sum.set(0.0);
                }
            },
        ));
    }
    let start = Rc::new(Cell::new(0.0_f64));
    let distance = |event: &TouchEvent| -> Option<f64> {
        let touches = event.touches();
        if touches.length() != 2 {
            return None;
        }
        let (a, b) = (touches.item(0)?, touches.item(1)?);
        let (dx, dy) = (
            (a.client_x() - b.client_x()) as f64,
            (a.client_y() - b.client_y()) as f64,
        );
        Some((dx * dx + dy * dy).sqrt())
    };
    {
        let start = start.clone();
        listeners.push(EventListener::new(&window, "touchstart", move |event| {
            if let Some(event) = event.dyn_ref::<TouchEvent>() {
                start.set(distance(event).unwrap_or(0.0));
            }
        }));
    }
    // passive (no `preventDefault`): the css `touch-action` keeps the page from zooming, and a listener that may stop the
    // scrolling would make every scroll on a phone wait for it
    listeners.push(EventListener::new(&window, "touchmove", move |event| {
        let Some(event) = event.dyn_ref::<TouchEvent>() else {
            return;
        };
        let (Some(now), true) = (distance(event), start.get() > 0.0) else {
            return;
        };
        let factor = now / start.get();
        if factor > 1.3 {
            link.send_message(SingleAlbumMessage::Zoom(-1));
            start.set(now);
        } else if factor < 0.77 {
            link.send_message(SingleAlbumMessage::Zoom(1));
            start.set(now);
        }
    }));
    listeners
}

/// Number of items to render as long as the list cannot be measured yet.
const FALLBACK_ITEMS: usize = 40;
/// More selected entries do not fit into an address (see docs/routing-next.md §4).
const MAX_SELECT_IN_URL: usize = 50;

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
    /// Scrolls the page to the row of the focused entry, once, as soon as the entry is in the list. Called after the
    /// rendering, when the spacers have made the page as high as the whole album.
    fn scroll_to_focus(&mut self, ctx: &Context<Self>) {
        let Some(focus) = self.focus.as_deref() else {
            return;
        };
        let Some(index) = self.entries.iter().position(|e| &*e.entry_id == focus) else {
            return;
        };
        let Some(list) = self.list_ref.cast::<HtmlElement>() else {
            return;
        };
        let Some(scroller) = list.closest("main").ok().flatten() else {
            return;
        };
        let width = list.client_width() as f64;
        let Some(item) = self
            .layout
            .items()
            .iter()
            .position(|item| matches!(item, Item::Row { start, end, .. } if (*start..*end).contains(&index)))
        else {
            return;
        };
        let list_top = list.get_bounding_client_rect().top() - scroller.get_bounding_client_rect().top()
            + scroller.scroll_top() as f64;
        // the row in the upper third of the screen
        let top = list_top + self.layout.offset(item, width) - scroller.client_height() as f64 / 3.0;
        scroller.set_scroll_top(top.max(0.0) as i32);
        self.written_focus = self.focus.take();
        ctx.link().send_message(SingleAlbumMessage::Recheck);
    }
    /// The entry in the upper third of the screen (the row that a day header stands for).
    fn entry_in_view(&self) -> Option<String> {
        self.index_in_view()
            .map(|index| self.entries[index].entry_id.to_string())
    }
    /// Index of the entry in the upper third of the screen (the first of its row).
    fn index_in_view(&self) -> Option<usize> {
        let list = self.list_ref.cast::<HtmlElement>()?;
        let scroller = list.closest("main").ok().flatten()?;
        let width = list.client_width() as f64;
        if width <= 0.0 || self.entries.is_empty() {
            return None;
        }
        let list_top = list.get_bounding_client_rect().top() - scroller.get_bounding_client_rect().top()
            + scroller.scroll_top() as f64;
        let probe = scroller.scroll_top() as f64 + scroller.client_height() as f64 / 3.0 - list_top;
        let item = self.layout.items().len().min(self.layout.item_at(probe, width));
        // a day header stands for the first row after it
        let Some(Item::Row { start, .. }) = self.layout.items()[item..]
            .iter()
            .find(|i| matches!(i, Item::Row { .. }))
        else {
            return None;
        };
        Some(*start)
    }
    /// Day and time of the photo in the upper third of the screen, for the sign while scrolling.
    fn scroll_text(&self) -> Option<String> {
        let entry = &self.entries[self.index_in_view()?];
        let millis = entry.created.as_ref()?.as_ref().timestamp_millis();
        Some(crate::utils::locale::day_time(millis))
    }
    /// Replaces the address by the same one with `focus=<entry in the upper third of the screen>`: whoever comes back
    /// to this page by the back button of the browser lands where he left. No new history entry.
    fn write_focus(&mut self, ctx: &Context<Self>) {
        let Some(focus) = self.entry_in_view() else {
            return;
        };
        if self.written_focus.as_deref() == Some(focus.as_str()) {
            return;
        }
        let Some((router, _)) = ctx.link().context::<RouterContext<AppRoute>>(Callback::from(|_| {})) else {
            return;
        };
        if let Some(AppRoute::Album {
            id,
            view: AlbumRoute::Grid { filter, select, .. },
        }) = router.active_target.clone()
        {
            self.written_focus = Some(focus.clone());
            router.replace(AppRoute::Album {
                id,
                view: AlbumRoute::Grid {
                    filter,
                    select,
                    focus: Some(focus),
                },
            });
        }
    }
    /// Writes the selection mode into the address (`replace`). The ids are listed only up to `MAX_SELECT_IN_URL`;
    /// a longer selection lives in the page only.
    fn write_select(&self, ctx: &Context<Self>, push: bool) {
        let Some((router, _)) = ctx.link().context::<RouterContext<AppRoute>>(Callback::from(|_| {})) else {
            return;
        };
        if let Some(AppRoute::Album {
            id,
            view: AlbumRoute::Grid { filter, focus, .. },
        }) = router.active_target.clone()
        {
            let select = self.select_mode.then(|| {
                let mut ids: Vec<Box<str>> = self.selected.iter().cloned().collect();
                ids.sort();
                if ids.len() > MAX_SELECT_IN_URL {
                    ids.clear();
                }
                IdList(ids.into())
            });
            let target = AppRoute::Album {
                id,
                view: AlbumRoute::Grid { filter, select, focus },
            };
            if push {
                router.push(target);
            } else {
                router.replace(target);
            }
        }
    }
    /// Shows the raw entries with the waiting tag changes.
    fn apply_pending(&mut self) {
        self.all_entries = if self.pending.is_empty() {
            self.raw_entries.clone()
        } else {
            Rc::new(pending::apply(&self.raw_entries, &self.pending))
        };
        self.refilter();
    }
    /// Applies the filter to everything the album has and lays out the result.
    fn refilter(&mut self) {
        self.facets = Rc::new(facets(&self.filter, &self.all_entries));
        let entries: Box<[AlbumEntry]> = if self.filter.is_empty() {
            self.all_entries.as_ref().clone()
        } else {
            self.filter.apply(&self.all_entries)
        };
        self.layout = Layout::new(&entries, ZOOM_RATIOS[self.zoom]);
        self.entries = Rc::new(entries);
        self.recheck();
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
        let resize =
            window().map(|w| EventListener::new(&w, "resize", move |_| link.send_message(SingleAlbumMessage::Recheck)));
        let access = ctx
            .link()
            .context::<Rc<DataAccess>>(Default::default())
            .map(|(access, _)| access);
        // stars of an earlier visit that did not reach the server yet
        if let Some(access) = &access {
            access.send_stars_later(1_000);
        }
        let sources = Sources::start(ctx.link().callback(SingleAlbumMessage::Available), access);
        let zoom = LocalStorage::get::<usize>(ZOOM_KEY)
            .ok()
            .filter(|z| *z < ZOOM_RATIOS.len())
            .unwrap_or(DEFAULT_ZOOM);
        Self {
            id: props.id.clone().into_boxed_str(),
            raw_entries: Rc::new(Box::new([])),
            pending: Default::default(),
            all_entries: Rc::new(Box::new([])),
            entries: Rc::new(Box::new([])),
            filter: props.filter.clone(),
            facets: Default::default(),
            select_mode: props.select.is_some(),
            select_pushed: false,
            download: None,
            filter_open: false,
            scroll_label: None,
            label_generation: 0,
            menu_open: false,
            host_tries: 0,
            _live: None,
            cast_message: None,
            avail: Availability::default(),
            _sources: Some(sources),
            last_toggled: None,
            selected: Rc::new(
                props
                    .select
                    .as_ref()
                    .map(|ids| ids.0.iter().cloned().collect())
                    .unwrap_or_default(),
            ),
            busy: false,
            edit_error: None,
            tag_input: Default::default(),
            layout: Layout::default(),
            range: 0..0,
            processing: Default::default(),
            list_ref: Default::default(),
            scroll_top: props.scroll_top,
            focus: props.focus.clone(),
            written_focus: props.focus.clone(),
            scroll_generation: 0,
            zoom,
            _resize: resize,
            _gestures: gestures(ctx.link().clone()),
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            SingleAlbumMessage::Zoom(delta) => {
                let zoom = (self.zoom as i32 + delta).clamp(0, ZOOM_RATIOS.len() as i32 - 1) as usize;
                if zoom == self.zoom {
                    return false;
                }
                // the rows change their height: keep the entry that is on screen where it is
                if self.focus.is_none() {
                    self.focus = self.entry_in_view();
                }
                self.zoom = zoom;
                if let Err(e) = LocalStorage::set(ZOOM_KEY, zoom) {
                    error!("Cannot store the zoom: {e}");
                }
                self.refilter();
                true
            }
            SingleAlbumMessage::ToggleMenu => {
                self.menu_open = !self.menu_open;
                true
            }
            SingleAlbumMessage::HostReady => true,
            SingleAlbumMessage::HideLabel(generation) => {
                if generation == self.label_generation && self.scroll_label.is_some() {
                    self.scroll_label = None;
                    true
                } else {
                    false
                }
            }
            SingleAlbumMessage::ToggleFilter => {
                self.filter_open = !self.filter_open;
                true
            }
            SingleAlbumMessage::FinishProgress => match &self.processing {
                ProcessingState::None | ProcessingState::Progress(_) => {
                    self.processing = ProcessingState::None;
                    true
                }
                ProcessingState::Error(_) => false,
            },
            SingleAlbumMessage::EntryList(entries) => {
                if self.raw_entries == entries {
                    false
                } else {
                    self.raw_entries = entries;
                    self.apply_pending();
                    true
                }
            }
            SingleAlbumMessage::UpdateProgress(p) => {
                self.processing = ProcessingState::Progress(p);
                true
            }
            SingleAlbumMessage::Live(event) => {
                if event.id == *self.id && event.kind == crate::utils::live::Kind::Modified {
                    let (scope, id) = (ctx.link().clone(), self.id.clone());
                    spawn_local(async move {
                        if let Err(e) = fetch_album_content(&scope, &id).await {
                            error!("Cannot refresh the album: {e}");
                        }
                    });
                }
                false
            }
            SingleAlbumMessage::DataError(e) => {
                self.processing = ProcessingState::Error(e);
                true
            }
            SingleAlbumMessage::Recheck => self.recheck(),
            SingleAlbumMessage::OpenDownload(whole) => {
                let items: Rc<[crate::download::Item]> = if whole {
                    self.all_entries.iter().map(Into::into).collect()
                } else {
                    self.all_entries
                        .iter()
                        .filter(|e| self.selected.contains(&*e.entry_id))
                        .map(Into::into)
                        .collect()
                };
                self.download = Some((items, whole));
                self.menu_open = false;
                true
            }
            SingleAlbumMessage::CloseDownload => {
                self.download = None;
                true
            }
            SingleAlbumMessage::SelectMode(on) => {
                // on a narrow window the menu covers the grid
                self.menu_open = false;
                self.selected = Default::default();
                if !on && self.select_pushed {
                    // back to the entry of the history from before: it ends the mode in the address as well
                    self.select_pushed = false;
                    self.select_mode = false;
                    if let Some(history) = web_sys::window().and_then(|w| w.history().ok()) {
                        let _ = history.back();
                    }
                    return true;
                }
                self.select_mode = on;
                self.select_pushed = on;
                self.write_select(ctx, on);
                true
            }
            SingleAlbumMessage::Toggle(id, shift) => {
                let mut selected = (*self.selected).clone();
                let anchor = self.last_toggled.clone().filter(|_| shift);
                let range = anchor.and_then(|anchor| {
                    let from = self.entries.iter().position(|e| *e.entry_id == *anchor)?;
                    let to = self.entries.iter().position(|e| *e.entry_id == *id)?;
                    Some(from.min(to)..=from.max(to))
                });
                if let Some(range) = range {
                    // shift: everything between the last click and this one
                    selected.extend(self.entries[range].iter().map(|e| e.entry_id.clone()));
                } else if !selected.remove(&id) {
                    selected.insert(id.clone());
                }
                self.last_toggled = Some(id);
                self.selected = Rc::new(selected);
                self.write_select(ctx, false);
                true
            }
            SingleAlbumMessage::Star(starred) => {
                let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) else {
                    return false;
                };
                if self.selected.is_empty() {
                    return false;
                }
                // shown at once; the data access keeps the wish and sends it a moment later
                let ids: Box<[Box<str>]> = self.selected.iter().cloned().collect();
                let raw: Box<[AlbumEntry]> = self
                    .raw_entries
                    .iter()
                    .map(|entry| {
                        let mut entry = entry.clone();
                        if self.selected.contains(&entry.entry_id) {
                            entry.starred = starred;
                        }
                        entry
                    })
                    .collect();
                self.raw_entries = Rc::new(raw);
                self.apply_pending();
                let album = self.id.clone();
                let scope = ctx.link().clone();
                spawn_local(async move {
                    if let Err(e) = access.set_stars(&album, &ids, starred).await {
                        scope.send_message(SingleAlbumMessage::PendingDone(Err(e)));
                    }
                });
                true
            }
            SingleAlbumMessage::SelectAll => {
                self.selected = Rc::new(self.entries.iter().map(|e| e.entry_id.clone()).collect());
                self.write_select(ctx, false);
                true
            }
            SingleAlbumMessage::ChangeTag(keyword, add) => {
                let keyword = keyword.trim().to_string();
                if keyword.is_empty() || self.busy || self.selected.is_empty() {
                    return false;
                }
                let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) else {
                    return false;
                };
                let ids: Box<[Box<str>]> = self.selected.iter().cloned().collect();
                let (store, delete) = pending::change(&self.pending, &self.id, &ids, &keyword, add);
                let mut map = (*self.pending).clone();
                for key in &delete {
                    map.remove(key);
                }
                for change in &store {
                    map.insert(change.key.clone(), change.clone());
                }
                self.pending = Rc::new(map);
                self.apply_pending();
                self.edit_error = None;
                if let Some(input) = self.tag_input.cast::<web_sys::HtmlInputElement>() {
                    input.set_value("");
                }
                let scope = ctx.link().clone();
                spawn_local(async move {
                    if let Err(e) = access.change_pending_keywords(store, delete).await {
                        scope.send_message(SingleAlbumMessage::PendingDone(Err(e)));
                    }
                });
                true
            }
            SingleAlbumMessage::PendingLoaded(list) => {
                self.pending = Rc::new(list.into_vec().into_iter().map(|p| (p.key.clone(), p)).collect());
                self.apply_pending();
                true
            }
            SingleAlbumMessage::SavePending => {
                let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) else {
                    return false;
                };
                if self.busy || self.pending.is_empty() {
                    return false;
                }
                let touched: HashSet<&str> = self.pending.values().map(|p| &*p.entry_id).collect();
                let entries: Box<[AlbumEntry]> = self
                    .raw_entries
                    .iter()
                    .filter(|e| touched.contains(&*e.entry_id))
                    .cloned()
                    .collect();
                let album = self.id.to_string();
                let scope = ctx.link().clone();
                self.busy = true;
                self.edit_error = None;
                spawn_local(async move {
                    let result = access.save_pending_keywords(&album, entries).await;
                    scope.send_message(SingleAlbumMessage::PendingDone(result));
                });
                true
            }
            SingleAlbumMessage::Available(change) => self.avail.apply(change),
            SingleAlbumMessage::CastDone(result) => {
                self.cast_message = Some(result);
                true
            }
            SingleAlbumMessage::CastSend(mode) => {
                let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) else {
                    return false;
                };
                let keys =
                    crate::cast::entries_of(self.selected.iter().map(|entry| (self.id.as_ref(), entry.as_ref())));
                self.cast_message = None;
                // the first part of `send` opens the device picker and has to run inside the click
                let future = crate::cast::send(access, keys, mode);
                ctx.link()
                    .send_future(async move { SingleAlbumMessage::CastDone(future.await) });
                true
            }
            SingleAlbumMessage::Diashow(add) => {
                let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) else {
                    return false;
                };
                let keys = crate::cast::entries_of(self.selected.iter().map(|entry| (&*self.id, &**entry)));
                spawn_local(async move {
                    let result = if add {
                        access.add_diashow(&keys).await
                    } else {
                        access.remove_diashow(&keys).await
                    };
                    if let Err(e) = result {
                        error!("Cannot change the presentation: {e}");
                    }
                });
                false
            }
            SingleAlbumMessage::CancelPending => {
                let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) else {
                    return false;
                };
                self.pending = Default::default();
                self.apply_pending();
                let album = self.id.to_string();
                let scope = ctx.link().clone();
                spawn_local(async move {
                    if let Err(e) = access.clear_pending_keywords(&album).await {
                        scope.send_message(SingleAlbumMessage::PendingDone(Err(e)));
                    }
                });
                true
            }
            SingleAlbumMessage::PendingDone(result) => {
                self.busy = false;
                match result {
                    Ok(changed) if !changed.is_empty() => {
                        // the server took the changes: its tags are the new state of the entries
                        let mut raw: Vec<AlbumEntry> = self.raw_entries.to_vec();
                        for entry in raw.iter_mut() {
                            if let Some(new) = changed.iter().find(|c| c.entry_id == entry.entry_id) {
                                entry.keywords = new.keywords.clone();
                            }
                        }
                        self.raw_entries = Rc::new(raw.into_boxed_slice());
                        self.pending = Default::default();
                        self.apply_pending();
                    }
                    Ok(_) => {}
                    Err(error) => self.edit_error = Some(error),
                }
                true
            }
            SingleAlbumMessage::SelectNone => {
                self.selected = Default::default();
                self.write_select(ctx, false);
                true
            }
            SingleAlbumMessage::ScrollSettled(generation) => {
                if generation == self.scroll_generation {
                    self.write_focus(ctx);
                }
                false
            }
        }
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        let mode = ctx.props().select.is_some();
        let mode_changed = mode != self.select_mode;
        if mode_changed {
            // the address was changed from outside (back button)
            self.select_mode = mode;
            self.select_pushed = self.select_pushed && mode;
            self.selected = Rc::new(
                ctx.props()
                    .select
                    .as_ref()
                    .map(|ids| ids.0.iter().cloned().collect())
                    .unwrap_or_default(),
            );
        }
        if ctx.props().filter != self.filter {
            self.filter = ctx.props().filter.clone();
            self.refilter();
            // another selection: from the top, and no entry to look for
            self.focus = None;
            if let Some(scroller) = self
                .list_ref
                .cast::<HtmlElement>()
                .and_then(|list| list.closest("main").ok().flatten())
            {
                scroller.set_scroll_top(0);
            }
            return true;
        }
        if ctx.props().focus != old_props.focus && ctx.props().focus != self.written_focus {
            self.focus = ctx.props().focus.clone();
        }
        let scroll_top = ctx.props().scroll_top;
        if self.scroll_top != scroll_top {
            self.scroll_top = scroll_top;
            self.scroll_generation = self.scroll_generation.wrapping_add(1);
            let generation = self.scroll_generation;
            let link = ctx.link().clone();
            spawn_local(async move {
                sleep(Duration::from_millis(400)).await;
                link.send_message(SingleAlbumMessage::ScrollSettled(generation));
            });
            // the sign with day and time: a rendering only when the text changes
            let text = self.scroll_text();
            let label_changed = text != self.scroll_label;
            self.scroll_label = text;
            self.label_generation = self.label_generation.wrapping_add(1);
            let label_generation = self.label_generation;
            let hide = ctx.link().clone();
            spawn_local(async move {
                sleep(Duration::from_millis(1500)).await;
                hide.send_message(SingleAlbumMessage::HideLabel(label_generation));
            });
            // only a change of the visible items needs a new rendering, not every scrolled pixel
            self.recheck() || mode_changed || label_changed
        } else {
            mode_changed
        }
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        let link = _ctx.link();
        let tag_editor = if self.select_mode && !self.selected.is_empty() && self.avail.edit {
            let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
            for entry in self.all_entries.iter().filter(|e| self.selected.contains(&*e.entry_id)) {
                for keyword in entry.keywords.iter() {
                    *counts.entry(keyword).or_default() += 1;
                }
            }
            let total = self.selected.len();
            let chips = counts.into_iter().map(|(keyword, count)| {
                let name: Box<str> = Box::from(keyword);
                let onclick = link.callback(move |_| SingleAlbumMessage::ChangeTag(name.clone(), false));
                yew::html_nested! {
                    <FlexItem>
                        <Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} {onclick} disabled={self.busy}
                            aria_label={format!("{keyword} bei allen ausgewählten entfernen (wird erst mit Speichern gesendet)")}
                            label={format!("{keyword} ({count}/{total}) ×")}/>
                    </FlexItem>
                }
            });
            let input_ref = self.tag_input.clone();
            let onsubmit = {
                let input_ref = input_ref.clone();
                link.batch_callback(move |e: web_sys::SubmitEvent| {
                    e.prevent_default();
                    input_ref
                        .cast::<web_sys::HtmlInputElement>()
                        .map(|input| SingleAlbumMessage::ChangeTag(input.value().into(), true))
                })
            };
            let error = self.edit_error.as_ref().map(|e| e.render_error_message());
            html! {
                <Stack gutter=true>
                    <form {onsubmit}>
                        <Flex space_items={[SpaceItems::Small]}>
                            // the native input stays: patternfly-yew's TextInput has no `list` attribute for the
                            // suggestions of the existing tags; the PatternFly wrapper class styles it
                            <FlexItem>
                                <span class="pf-v6-c-form-control">
                                    <input type="text" ref={input_ref} placeholder="Stichwort für alle ausgewählten (Speichern sendet)" list="album-keywords" disabled={self.busy}/>
                                </span>
                                <datalist id="album-keywords">
                                    {for self.facets.keywords.iter().map(|(k, _)| html!{<option value={k.to_string()}/>})}
                                </datalist>
                            </FlexItem>
                            <FlexItem><Button r#type={ButtonType::Submit} variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={self.busy} label="Hinzufügen"/></FlexItem>
                        </Flex>
                    </form>
                    <Flex space_items={[SpaceItems::Small]}>{for chips}</Flex>
                    {error}
                </Stack>
            }
        } else {
            html! {}
        };
        let pending_bar = if self.pending.is_empty() {
            html! {}
        } else {
            html! {
                <div class="top-bar"><Flex space_items={[SpaceItems::Small]} modifiers={[FlexModifier::Align(Alignment::Center)]}>
                    <FlexItem><strong>{format!("{} ausstehende Änderungen", self.pending.len())}</strong></FlexItem>
                    <FlexItem><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={self.busy} onclick={link.callback(|_| SingleAlbumMessage::SavePending)} label={format!("Speichern ({})", self.pending.len())}/></FlexItem>
                    <FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.busy} onclick={link.callback(|_| SingleAlbumMessage::CancelPending)} label="Verwerfen"/></FlexItem>
                </Flex></div>
            }
        };
        // selection: the bar sticks to the bottom of the page, with the tags and the presentation
        // a selection only makes sense when something can be done with it
        // one switch that turns the mode on and off at the same place; it stays while the mode is on
        let select_start = if !self.select_mode && !(self.avail.edit || self.avail.presentation || self.avail.cast) {
            html! {}
        } else {
            let on = self.select_mode;
            html! {
                <Button variant={if on { ButtonVariant::Primary } else { ButtonVariant::Secondary }} size={ButtonSize::Small}
                    onclick={link.callback(move |_| SingleAlbumMessage::SelectMode(!on))} label="Auswählen"/>
            }
        };
        let cast_buttons: Vec<_> = if self.avail.cast {
            vec![
                yew::html_nested! {<FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.selected.is_empty()} onclick={link.callback(|_| SingleAlbumMessage::CastSend(crate::cast::SendMode::Next))} label="Chromecast: als Nächstes"/></FlexItem>},
                yew::html_nested! {<FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.selected.is_empty()} onclick={link.callback(|_| SingleAlbumMessage::CastSend(crate::cast::SendMode::Append))} label="Chromecast: anhängen"/></FlexItem>},
            ]
        } else {
            Vec::new()
        };
        let cast_alert = match &self.cast_message {
            None => html! {},
            Some(Ok(sent)) => html! {<Alert inline=true r#type={AlertType::Success} title={sent.to_string()}/>},
            Some(Err(error)) => html! {<Alert inline=true r#type={AlertType::Danger} title={error.to_string()}/>},
        };
        let select_bar = if self.select_mode {
            html! {
                <div class="top-bar">
                    {cast_alert}
                    {tag_editor.clone()}
                    <Flex space_items={[SpaceItems::Small]} modifiers={[FlexModifier::Align(Alignment::Center)]}>
                        <FlexItem><strong>{format!("{} ausgewählt", self.selected.len())}</strong></FlexItem>
                        <FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} onclick={link.callback(|_| SingleAlbumMessage::SelectAll)} label={format!("Alle ({})", self.entries.len())}/></FlexItem>
                        <FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} onclick={link.callback(|_| SingleAlbumMessage::SelectNone)} label="Keine"/></FlexItem>
                        {for self.avail.presentation.then(|| yew::html_nested! {<FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.selected.is_empty()} onclick={link.callback(|_| SingleAlbumMessage::Diashow(true))} label="Zur Präsentation"/></FlexItem>})}
                        {for self.avail.presentation.then(|| yew::html_nested! {<FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.selected.is_empty()} onclick={link.callback(|_| SingleAlbumMessage::Diashow(false))} label="Aus Präsentation"/></FlexItem>})}
                        {for self.avail.edit.then(|| yew::html_nested! {<FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.selected.is_empty()} onclick={link.callback(|_| SingleAlbumMessage::Star(true))} label="\u{2605} Stern setzen"/></FlexItem>})}
                        {for self.avail.edit.then(|| yew::html_nested! {<FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.selected.is_empty()} onclick={link.callback(|_| SingleAlbumMessage::Star(false))} label="Stern entfernen"/></FlexItem>})}
                        <FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.selected.is_empty()} onclick={link.callback(|_| SingleAlbumMessage::OpenDownload(false))} label="Herunterladen"/></FlexItem>
                        {for cast_buttons}
                    </Flex>
                </div>
            }
        } else {
            html! {}
        };
        let indicator = match &self.processing {
            ProcessingState::None => html! {},
            ProcessingState::Progress(value) => {
                html! {<Progress description="Lade Album Inhalt" {value}/>}
            }
            // the stored state is on screen: a hint instead of an error page
            ProcessingState::Error(error) if !self.raw_entries.is_empty() => html! {
                <Alert inline=true r#type={AlertType::Warning}
                    title="Der Server ist nicht erreichbar. Gezeigt wird der gespeicherte Stand.">
                    {yew::AttrValue::from(error.lookup_error_message().1.into_owned())}
                </Alert>
            },
            ProcessingState::Error(error) => error.render_error_message(),
        };
        let end = self.layout.items().len();
        let range = self.range.start.min(end)..self.range.end.min(end);
        let before = spacer("before", self.layout.extent(0..range.start));
        let after = spacer("after", self.layout.extent(range.end..end));
        let items = self.layout.items()[range].iter().map(|item| match item {
            Item::Header(date, count) => html! {
                <li key={format!("day-{date}")} class="day-header">
                    {format!("{} · {} {}", crate::utils::locale::day_long(*date), count, if *count == 1 { "Medium" } else { "Medien" })}
                </li>
            },
            Item::Row { start, end, height } => {
                let images: Rc<[AlbumEntry]> = self.entries[*start..*end].into();
                let key = images[0].entry_id.to_string();
                let height = *height;
                let selected = self.select_mode.then(|| self.selected.clone());
                let on_toggle = _ctx.link().callback(|(id, shift)| SingleAlbumMessage::Toggle(id, shift));
                html! {<li {key}><ImageRow {images} {height} filter={self.filter.clone()} {selected} {on_toggle}/></li>}
            }
        });
        // the functions live in the header (`#header-actions`), the grid has the whole page
        let actions = html! {
            <div class="album-actions">
                <Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} onclick={link.callback(|_| SingleAlbumMessage::ToggleMenu)}
                    label={if self.menu_open { "Funktionen ▴" } else { "Funktionen ▾" }}/>
                <div class={if self.menu_open { "actions-drop open" } else { "actions-drop" }}>
                    <div class="actions-buttons">
                        {select_start}
                        <Button variant={if self.filter.is_empty() { ButtonVariant::Secondary } else { ButtonVariant::Primary }}
                            size={ButtonSize::Small} onclick={link.callback(|_| SingleAlbumMessage::ToggleFilter)}
                            label={if self.filter_open { "Filter ▴" } else { "Filter ▾" }}/>
                        <Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.zoom == 0}
                            onclick={link.callback(|_| SingleAlbumMessage::Zoom(-1))} label="Größer"/>
                        <Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.zoom + 1 == ZOOM_RATIOS.len()}
                            onclick={link.callback(|_| SingleAlbumMessage::Zoom(1))} label="Kleiner"/>
                        <Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={self.all_entries.is_empty()}
                            onclick={link.callback(|_| SingleAlbumMessage::OpenDownload(true))} label="Album herunterladen"/>
                        <crate::pages::admin::album_manage::ManageLink id={self.id.to_string()}/>
                        <CompetitionMenu id={self.id.to_string()}/>
                    </div>
                    if self.filter_open {
                        <div class="actions-panel">
                            <FilterPanel filter={self.filter.clone()} facets={self.facets.clone()}/>
                        </div>
                    }
                </div>
            </div>
        };
        let portal = window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("header-actions"))
            .map(|host| yew::create_portal(actions, host));
        let download = self.download.as_ref().map(|(items, whole_album)| {
            html! {
                <crate::components::download::DownloadDialog album_id={Rc::<str>::from(&*self.id)} items={items.clone()}
                    whole_album={*whole_album} on_close={link.callback(|_| SingleAlbumMessage::CloseDownload)}/>
            }
        });
        html! {<>
            {portal}
            {download}
            <div>
                <div class="scroll-label-wrap" aria-hidden="true">
                    {self.scroll_label.as_ref().map(|text| html! {<span class="scroll-label">{text.clone()}</span>})}
                </div>
                <div class="top-bars">
                    {select_bar}
                    {pending_bar}
                </div>
                {indicator}
                {self.edit_error.as_ref().filter(|_| !self.select_mode || self.selected.is_empty()).map(|e| e.render_error_message())}
                <ol class="image-blocks" ref={self.list_ref.clone()}>
                    {before}
                    {for items}
                    {after}
                </ol>
            </div>
        </>}
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render {
            if let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) {
                self._live = Some(crate::utils::live::LiveAlbums::start(
                    access,
                    ctx.link().callback(SingleAlbumMessage::Live),
                ));
            }
            let scope = ctx.link().clone();
            let id = self.id.clone();
            spawn_local(async move {
                if let Some((access, _)) = scope.context::<Rc<DataAccess>>(Default::default()) {
                    if let Ok(list) = access.pending_keywords(&id).await {
                        scope.send_message(SingleAlbumMessage::PendingLoaded(list));
                    }
                }
                if let Err(e) = fetch_album_content(&scope, &id).await {
                    error!("Cannot get album list: {e}");
                }
                scope.send_message(SingleAlbumMessage::FinishProgress);
            });
        }
        // the header may be drawn after this page: ask again a moment later
        if self.host_tries < 50
            && window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("header-actions"))
                .is_none()
        {
            self.host_tries += 1;
            let link = ctx.link().clone();
            spawn_local(async move {
                sleep(Duration::from_millis(100)).await;
                link.send_message(SingleAlbumMessage::HostReady);
            });
        }
        self.scroll_to_focus(ctx);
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
            DataFetchMessage::Progress(p) => scope.send_message(SingleAlbumMessage::UpdateProgress(p)),
            DataFetchMessage::Error(error) => {
                scope.send_message(SingleAlbumMessage::DataError(error));
            }
        }
    }
    Ok(())
}
/// One row of the grid (also used by the page of the stars).
#[derive(Properties, PartialEq)]
pub(crate) struct ImageRowProps {
    pub images: Rc<[AlbumEntry]>,
    /// in `1 / HEIGHT_SCALE` of the width
    pub height: u32,
    /// the links to the single view carry the filter
    pub filter: FilterParams,
    /// `Some` in the selection mode
    #[prop_or_default]
    pub selected: Option<Rc<HashSet<Box<str>>>>,
    #[prop_or_default]
    pub on_toggle: Callback<(Box<str>, bool)>,
}

#[function_component]
pub(crate) fn ImageRow(
    ImageRowProps {
        images,
        height,
        filter,
        selected,
        on_toggle,
    }: &ImageRowProps,
) -> Html {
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
            let target=AppRoute::entry(entry.album_id.to_string(), entry.entry_id.to_string(), filter.clone());
            let is_selected = selected.as_ref().map(|set| set.contains(&*entry.entry_id));
            let on_toggle = {
                let on_toggle = on_toggle.clone();
                let id: Box<str> = entry.entry_id.clone();
                Callback::from(move |shift: bool| on_toggle.emit((id.clone(), shift)))
            };
            html!(<Image {entry} rendered=true {target} selected={is_selected} on_toggle={Some(on_toggle)} show_star=true/>)
        })
    }</div>)
}
