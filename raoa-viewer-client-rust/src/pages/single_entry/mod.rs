mod actions;
mod video;

use crate::{
    components::image::Image,
    data::{
        server_api::graphql::model::{album_manage_update, AlbumManageUpdate},
        storage::AlbumEntry,
        DataAccess, DataAccessError, DataFetchMessage,
    },
    error::FrontendError,
    pages::app::{
        params::FilterParams,
        routing::{AlbumRoute, AppRoute},
    },
    utils::{
        availability::{Availability, Change, Sources},
        swiper::Swiper,
    },
};
use log::error;
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Flex, FlexItem, Icon, Label, Level, SpaceItems, Stack, StackItem, Title,
};
use std::{cmp::Ordering, rc::Rc};
use tokio_stream::StreamExt;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement};
use yew::{
    html, html::Scope, html_nested, platform::spawn_local, virtual_dom::VNode, Callback, Component, Context, Html,
    NodeRef, Properties,
};
use yew_nested_router::prelude::RouterContext;

pub struct SingleEntry {
    album_id: Box<str>,
    entry_id: Box<str>,
    image_slider_ref: NodeRef,
    video_root_ref: NodeRef,
    key_listener: Option<gloo::events::EventListener>,
    /// the photo fills the screen (the browser tells us when that changes: also the escape key ends it)
    fullscreen: bool,
    fullscreen_listener: Option<gloo::events::EventListener>,
    slide_change_listener: Option<gloo::events::EventListener>,
    entries_of_album: Box<[AlbumEntry]>,
    /// tag changes that wait for "Speichern" in the grid: shown here as well
    pending: std::collections::HashMap<Box<str>, crate::data::storage::PendingKeyword>,
    prev_entry: Option<AlbumEntry>,
    entry: Option<AlbumEntry>,
    next_entry: Option<AlbumEntry>,
    router_context: Option<RouterContext<AppRoute>>,
    /// whether the entry is among the photos of the presentation
    in_diashow: bool,
    /// a download or share is running
    busy: bool,
    action_error: Option<ActionError>,
    tag_input: NodeRef,
    /// the size of a video for download and share (pixels of the longer side)
    video_length: u16,
    /// which buttons make sense: presentation open, Chromecast connected, rights of the user
    avail: Availability,
    /// keeps `avail` up to date as long as the page is open
    _sources: Option<Sources>,
    /// a confirmation next to the actions
    done_message: Option<Box<str>>,
}
#[derive(Debug, Default)]
pub enum SingleEntryMessage {
    #[default]
    Noop,
    OnSlideChange,
    UpdateDataFetch(DataFetchMessage<Box<[AlbumEntry]>>),
    PendingLoaded(Box<[crate::data::storage::PendingKeyword]>),
    ActivateEntry(Box<str>),
    SlidePrev,
    SlideNext,
    /// (entry id, whether it is in the presentation)
    DiashowState(Box<str>, bool),
    ToggleDiashow,
    /// show the photo in the presentation windows now
    ShowNow,
    /// the photo to the Chromecast (now, as the next or at the end)
    CastSend(crate::cast::SendMode),
    CastDone(Result<crate::cast::Sent, crate::cast::api::CastError>),
    /// a presentation window, a Chromecast or a right appeared or went away
    Available(Change),
    /// the details on or off (narrow screens; the address keeps it)
    ToggleInfo,
    /// the photo on the whole screen or back
    ToggleFullscreen,
    /// the browser entered or left the full screen mode
    FullscreenChanged,
    Download,
    Share,
    /// a download or share has ended (the error text, if any)
    ActionDone(Option<ActionError>),
    /// add (`true`) or remove a tag of the shown entry; it waits for "Speichern" in the album
    ChangeTag(Box<str>, bool),
    /// the quality of a video for download and share
    VideoLength(u16),
    /// make the entry the cover of the album
    SetCover,
    /// set or take away the own star of the shown entry (key `s`)
    ToggleStar,
    CoverDone(Result<(), DataAccessError>),
}
/// What went wrong with an action of the detail panel (the text is made when it is shown).
#[derive(Debug, thiserror::Error)]
pub enum ActionError {
    #[error("Herunterladen fehlgeschlagen: {0}")]
    Download(DataAccessError),
    #[error("{0}")]
    Share(actions::ShareError),
    #[error("Titelbild konnte nicht gesetzt werden: {0}")]
    Cover(DataAccessError),
    #[error("{0}")]
    Cast(crate::cast::api::CastError),
}
#[derive(Properties, PartialEq, Debug)]
pub struct SingleEntryProps {
    pub album_id: String,
    pub entry_id: String,
    #[prop_or_default]
    pub filter: FilterParams,
    /// the detail panel is open (`info` in the address)
    #[prop_or_default]
    pub info: bool,
}

impl SingleEntry {
    /// The swiper of the element as it is now. The element initializes itself a moment after the first render and
    /// replaces its swiper then, so a handle kept from the first render would be a destroyed one.
    fn swiper(&self) -> Option<Swiper> {
        let node = self.image_slider_ref.cast::<HtmlElement>()?;
        Swiper::new(node).ok().inspect(|swiper| swiper.enable_zoom())
    }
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
        let access = ctx
            .link()
            .context::<Rc<DataAccess>>(Default::default())
            .map(|(access, _)| access);
        let sources = Sources::start(ctx.link().callback(SingleEntryMessage::Available), access);
        Self {
            album_id: props.album_id.clone().into_boxed_str(),
            entry_id: props.entry_id.clone().into_boxed_str(),
            image_slider_ref: Default::default(),
            video_root_ref: Default::default(),
            key_listener: None,
            fullscreen: false,
            fullscreen_listener: None,
            slide_change_listener: None,
            entries_of_album: Box::new([]),
            pending: Default::default(),
            tag_input: Default::default(),
            prev_entry: None,
            entry: None,
            next_entry: None,
            router_context,
            in_diashow: false,
            busy: false,
            action_error: None,
            video_length: 1600,
            avail: Availability::default(),
            _sources: Some(sources),
            done_message: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            SingleEntryMessage::SlideNext => {
                if let Some(swiper) = self.swiper() {
                    swiper.slide_next();
                }
                false
            }
            SingleEntryMessage::SlidePrev => {
                if let Some(swiper) = self.swiper() {
                    swiper.slide_prev();
                }
                false
            }
            SingleEntryMessage::OnSlideChange => {
                // after the transition: the slides get their new neighbours and the middle one is shown again
                if let Some(swiper) = self.swiper() {
                    let replacement = match swiper.active_index() {
                        0 => Some(self.prev_entry.as_ref()),
                        2 => Some(self.next_entry.as_ref()),
                        _ => None,
                    };
                    match replacement {
                        Some(Some(entry)) => {
                            let entry_id = entry.entry_id.to_string().into_boxed_str();
                            ctx.link().send_message(SingleEntryMessage::ActivateEntry(entry_id));
                        }
                        // empty slide at the end of the album: back to the entry
                        Some(None) => swiper.slide_to(1),
                        None => {}
                    }
                }
                false
            }
            SingleEntryMessage::ChangeTag(keyword, add) => {
                let keyword: Box<str> = keyword.trim().into();
                let Some(current) = self.entry.clone() else {
                    return false;
                };
                if keyword.is_empty() {
                    return false;
                }
                if let Some(input) = self.tag_input.cast::<web_sys::HtmlInputElement>() {
                    input.set_value("");
                }
                let (store, delete) = crate::pending::change(
                    &self.pending,
                    &self.album_id,
                    std::slice::from_ref(&current.entry_id),
                    &keyword,
                    add,
                );
                for key in &delete {
                    self.pending.remove(key);
                }
                for change in &store {
                    self.pending.insert(change.key.clone(), change.clone());
                }
                let change_keywords = |entry: &mut AlbumEntry| {
                    let mut keywords = entry.keywords.to_vec();
                    let present = keywords.iter().position(|k| **k == *keyword);
                    match (add, present) {
                        (true, None) => keywords.push(keyword.clone()),
                        (false, Some(index)) => {
                            keywords.remove(index);
                        }
                        _ => {}
                    }
                    entry.keywords = keywords.into_boxed_slice();
                };
                if let Some(entry) = self.entry.as_mut() {
                    change_keywords(entry);
                }
                if let Some(entry) = self
                    .entries_of_album
                    .iter_mut()
                    .find(|e| e.entry_id == current.entry_id)
                {
                    change_keywords(entry);
                }
                if let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) {
                    spawn_local(async move {
                        let _ = access.change_pending_keywords(store, delete).await;
                    });
                }
                true
            }
            SingleEntryMessage::PendingLoaded(list) => {
                self.pending = list.into_vec().into_iter().map(|p| (p.key.clone(), p)).collect();
                false
            }
            SingleEntryMessage::UpdateDataFetch(fetch_update) => match fetch_update {
                DataFetchMessage::Data(data) => {
                    let mut data = crate::pending::apply(&data, &self.pending);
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
                        filtered
                    } else {
                        data
                    };
                    ctx.link()
                        .send_message(SingleEntryMessage::ActivateEntry(self.entry_id.clone()));
                    false
                }
                DataFetchMessage::Progress(_) => false,
                DataFetchMessage::Error(error) => {
                    error!("Cannot load the entries of the album: {error}");
                    false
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
                    self.done_message = None;
                    if let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) {
                        let scope = ctx.link().clone();
                        let key: crate::data::storage::EntryKey =
                            (Box::from(&*self.album_id), Box::from(&*self.entry_id));
                        spawn_local(async move {
                            if let Ok(list) = access.diashow().await {
                                let state = list.contains(&key);
                                scope.send_message(SingleEntryMessage::DiashowState(key.1, state));
                            }
                        });
                    }
                    let target = AppRoute::Album {
                        id: self.album_id.to_string(),
                        view: AlbumRoute::Entry {
                            id: self.entry_id.to_string(),
                            filter: ctx.props().filter.clone(),
                            info: ctx.props().info.then_some(true),
                        },
                    };
                    if let Some(router_context) = self.router_context.clone() {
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
                let key = crate::cast::entries_of([(self.album_id.as_ref(), self.entry_id.as_ref())]);
                if let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) {
                    spawn_local(async move {
                        let result = if target {
                            access.add_diashow(&key).await
                        } else {
                            access.remove_diashow(&key).await
                        };
                        if let Err(e) = result {
                            error!("Cannot change the presentation: {e}");
                        }
                    });
                }
                true
            }
            SingleEntryMessage::Available(change) => self.avail.apply(change),
            SingleEntryMessage::CastDone(result) => {
                match result {
                    Ok(sent) => self.done_message = Some(sent.to_string().into()),
                    Err(error) => self.action_error = Some(ActionError::Cast(error)),
                }
                true
            }
            SingleEntryMessage::CastSend(mode) => {
                let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) else {
                    return false;
                };
                self.action_error = None;
                self.done_message = None;
                let key = crate::cast::entries_of([(self.album_id.as_ref(), self.entry_id.as_ref())]);
                // the first part of `send` opens the device picker and has to run inside the click
                let future = crate::cast::send(access, key, mode);
                ctx.link()
                    .send_future(async move { SingleEntryMessage::CastDone(future.await) });
                true
            }
            SingleEntryMessage::ShowNow => {
                crate::pages::presentation::show(&self.album_id, &self.entry_id);
                false
            }
            SingleEntryMessage::ToggleFullscreen => {
                let document = gloo::utils::document();
                if document.fullscreen_element().is_some() {
                    document.exit_fullscreen();
                } else if let Some(root) = self.video_root_ref.cast::<HtmlElement>() {
                    // refused without a user gesture or by an old browser: nothing to do then
                    let _ = root.request_fullscreen();
                }
                false
            }
            SingleEntryMessage::FullscreenChanged => {
                let on = gloo::utils::document().fullscreen_element().is_some();
                if on == self.fullscreen {
                    return false;
                }
                self.fullscreen = on;
                // the slides have another size now
                if let Some(swiper) = self.swiper() {
                    swiper.update();
                }
                true
            }
            SingleEntryMessage::ToggleInfo => {
                if let Some(router) = self.router_context.clone() {
                    router.replace(AppRoute::Album {
                        id: self.album_id.to_string(),
                        view: AlbumRoute::Entry {
                            id: self.entry_id.to_string(),
                            filter: ctx.props().filter.clone(),
                            info: Some(!ctx.props().info).filter(|open| *open),
                        },
                    });
                }
                false
            }
            SingleEntryMessage::Download | SingleEntryMessage::Share => {
                let (Some(entry), Some((access, _))) = (
                    self.entry.clone(),
                    ctx.link().context::<Rc<DataAccess>>(Default::default()),
                ) else {
                    return false;
                };
                let share = matches!(msg, SingleEntryMessage::Share);
                let video_length = self.video_length;
                self.busy = true;
                self.action_error = None;
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let result = match access.download_blob(&entry, video_length).await {
                        Ok(blob) if share => actions::share(&blob, &entry.name, &entry.name)
                            .await
                            .map(|_| ())
                            .map_err(ActionError::Share),
                        Ok(blob) => {
                            actions::save(&blob, &entry.name);
                            Ok(())
                        }
                        Err(e) => Err(ActionError::Download(e)),
                    };
                    scope.send_message(SingleEntryMessage::ActionDone(result.err()));
                });
                true
            }
            SingleEntryMessage::ToggleStar => {
                let (Some(access), Some(entry), true) = (
                    ctx.link().context::<Rc<DataAccess>>(Default::default()).map(|(a, _)| a),
                    self.entry.as_mut(),
                    self.avail.edit,
                ) else {
                    return false;
                };
                let starred = !entry.starred;
                entry.starred = starred;
                let album: Box<str> = entry.album_id.clone();
                let id: Box<str> = entry.entry_id.clone();
                if let Some(listed) = self.entries_of_album.iter_mut().find(|e| e.entry_id == id) {
                    listed.starred = starred;
                }
                // the data access keeps the wish (also offline) and sends it a moment after the last change
                spawn_local(async move {
                    if let Err(e) = access.set_stars(&album, &[id], starred).await {
                        error!("Cannot keep the star: {e}");
                    }
                });
                true
            }
            SingleEntryMessage::SetCover => {
                let (Some(access), Some(entry)) = (
                    ctx.link().context::<Rc<DataAccess>>(Default::default()).map(|(a, _)| a),
                    self.entry.clone(),
                ) else {
                    return false;
                };
                self.busy = true;
                self.action_error = None;
                self.done_message = None;
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let result = access
                        .graphql::<AlbumManageUpdate>(album_manage_update::Variables {
                            id: entry.album_id.to_string(),
                            update: album_manage_update::AlbumUpdate {
                                new_album_title: None,
                                // the server looks the cover up by file name
                                new_title_entry: Some(entry.name.to_string()),
                                new_labels: Vec::new(),
                                remove_labels: Vec::new(),
                                autoadd: None,
                            },
                        })
                        .await
                        .map(|_| ());
                    scope.send_message(SingleEntryMessage::CoverDone(result));
                });
                true
            }
            SingleEntryMessage::CoverDone(result) => {
                self.busy = false;
                match result {
                    Ok(()) => self.done_message = Some("Als Titelbild des Albums gesetzt.".into()),
                    Err(e) => self.action_error = Some(ActionError::Cover(e)),
                }
                true
            }
            SingleEntryMessage::VideoLength(length) => {
                self.video_length = length;
                true
            }
            SingleEntryMessage::ActionDone(error) => {
                self.busy = false;
                self.action_error = error;
                true
            }
            SingleEntryMessage::Noop => false,
        }
    }

    fn changed(&mut self, ctx: &Context<Self>, _old_props: &Self::Properties) -> bool {
        // an address from outside (not our own `replace`, which carries the entry that is shown already)
        let props = ctx.props();
        if *props.entry_id != *self.entry_id && !self.entries_of_album.is_empty() {
            ctx.link().send_message(SingleEntryMessage::ActivateEntry(
                props.entry_id.clone().into_boxed_str(),
            ));
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let image_slider_ref = self.image_slider_ref.clone();
        let video_root_ref = self.video_root_ref.clone();
        let onclick_next = ctx.link().callback(|_| SingleEntryMessage::SlideNext);
        let onclick_previous = ctx.link().callback(|_| SingleEntryMessage::SlidePrev);
        let link = ctx.link();
        let position = self.entry.as_ref().and_then(|entry| {
            self.entries_of_album
                .iter()
                .position(|e| e.entry_id == entry.entry_id)
                .map(|index| format!("{} / {}", index + 1, self.entries_of_album.len()))
        });
        let panel_class = if ctx.props().info {
            "entry-panel open"
        } else {
            "entry-panel"
        };
        let panel = self.entry.as_ref().map(|entry| {
            let facts = [
                ("Aufnahme", entry.created.as_ref().map(|t| crate::utils::locale::date_time(t.as_ref().timestamp_millis()))),
                ("Kamera", entry.camera_model.as_ref().map(|c| c.to_string())),
                (
                    "Belichtung",
                    entry.exposure_time.map(|time| {
                        if time > 0 && time < 1_000_000_000 {
                            format!("1/{:.0} s", 1_000_000_000f64 / time as f64)
                        } else {
                            format!("{:.1} s", time as f64 / 1_000_000_000f64)
                        }
                    }),
                ),
                ("ISO", entry.iso_speed_ratings.map(|iso| format!("{iso}"))),
                ("Brennweite", entry.focal_length_35.map(|length| format!("{length} mm"))),
            ];
            let facts = facts.into_iter().filter_map(|(name, value)| {
                value.map(|value| html! {<div><span class="entry-fact-name">{name}</span>{value}</div>})
            });
            let labels = entry.keywords.iter().map(|keyword| {
                let name: Box<str> = keyword.clone();
                let onclose = link.callback({
                    let name = name.clone();
                    move |_| SingleEntryMessage::ChangeTag(name.clone(), false)
                });
                let onclose = self.avail.edit.then_some(onclose);
                html_nested! {<FlexItem key={name.to_string()}><Label label={name.to_string()} compact=true {onclose}/></FlexItem>}
            });
            let onsubmit = {
                let input_ref = self.tag_input.clone();
                link.batch_callback(move |e: web_sys::SubmitEvent| {
                    e.prevent_default();
                    input_ref
                        .cast::<web_sys::HtmlInputElement>()
                        .map(|input| SingleEntryMessage::ChangeTag(input.value().into(), true))
                })
            };
            let mut known: Vec<&str> = self
                .entries_of_album
                .iter()
                .flat_map(|e| e.keywords.iter().map(|k| &**k))
                .collect();
            known.sort_unstable();
            known.dedup();
            let video = entry.is_video();
            html! {
                <aside class={panel_class} aria-label="Details">
                    <Stack gutter=true>
                        <StackItem><Title level={Level::H2}>{entry.name.to_string()}</Title></StackItem>
                        <StackItem>{for facts}</StackItem>
                        <StackItem><Flex space_items={[SpaceItems::Small]}>{for labels}</Flex></StackItem>
                        {for self.avail.edit.then(|| html_nested! {
                        <StackItem>
                            <form {onsubmit}>
                                <Flex space_items={[SpaceItems::Small]}>
                                    <FlexItem>
                                        <span class="pf-v6-c-form-control">
                                            <input type="text" ref={self.tag_input.clone()} placeholder="+ Tag" list="entry-keywords"/>
                                        </span>
                                        <datalist id="entry-keywords">
                                            {for known.iter().map(|k| html!{<option value={k.to_string()}/>})}
                                        </datalist>
                                    </FlexItem>
                                    <FlexItem><Button r#type={patternfly_yew::prelude::ButtonType::Submit} variant={ButtonVariant::Secondary} label="Hinzufügen"/></FlexItem>
                                </Flex>
                            </form>
                            if !self.pending.is_empty() {
                                <small>{"Tag-Änderungen warten auf „Speichern“ im Album."}</small>
                            }
                        </StackItem>
                        })}
                        {for video.then(|| {
                            let choose = link.batch_callback(|e: web_sys::Event| {
                                e.target()
                                    .and_then(|t| t.dyn_into::<web_sys::HtmlSelectElement>().ok())
                                    .map(|select| SingleEntryMessage::VideoLength(select.value().parse().unwrap_or(1600)))
                            });
                            html_nested! {
                                <StackItem>
                                    <label>{"Qualität des Videos für Download und Teilen "}
                                        <span class="pf-v6-c-form-control">
                                            <select onchange={choose}>
                                                <option value="1600" selected={self.video_length == 1600}>{"Hoch (1600 Pixel)"}</option>
                                                <option value="800" selected={self.video_length == 800}>{"Niedrig (800 Pixel)"}</option>
                                            </select>
                                        </span>
                                    </label>
                                </StackItem>
                            }
                        })}
                        <StackItem>
                            <Flex space_items={[SpaceItems::Small]}>
                                <FlexItem><Button variant={ButtonVariant::Secondary} disabled={self.busy}
                                    onclick={link.callback(|_| SingleEntryMessage::Download)}
                                    label={if video { "Video herunterladen" } else { "Herunterladen" }}/></FlexItem>
                                {for actions::can_share().then(|| html_nested! {
                                    <FlexItem><Button variant={ButtonVariant::Secondary} disabled={self.busy}
                                        onclick={link.callback(|_| SingleEntryMessage::Share)} label="Teilen"/></FlexItem>
                                })}
                                {for self.avail.presentation.then(|| html_nested! {
                                    <FlexItem><Button variant={ButtonVariant::Secondary}
                                        onclick={link.callback(|_| SingleEntryMessage::ToggleDiashow)}
                                        label={if self.in_diashow { "Aus Präsentation entfernen" } else { "Zur Präsentation" }}/></FlexItem>
                                })}
                                {for self.avail.presentation.then(|| html_nested! {
                                    <FlexItem><Button variant={ButtonVariant::Secondary}
                                        onclick={link.callback(|_| SingleEntryMessage::ShowNow)} label="Jetzt zeigen"/></FlexItem>
                                })}
                                {for self.avail.cast.then(|| html_nested! {
                                    <FlexItem><Button variant={ButtonVariant::Secondary}
                                        onclick={link.callback(|_| SingleEntryMessage::CastSend(crate::cast::SendMode::Now))}
                                        label="Auf Chromecast zeigen"/></FlexItem>
                                })}
                                {for self.avail.cast.then(|| html_nested! {
                                    <FlexItem><Button variant={ButtonVariant::Secondary}
                                        onclick={link.callback(|_| SingleEntryMessage::CastSend(crate::cast::SendMode::Append))}
                                        label="An Chromecast anhängen"/></FlexItem>
                                })}
                                {for self.avail.edit.then(|| html_nested! {
                                    <FlexItem><Button variant={ButtonVariant::Secondary} disabled={self.busy}
                                        onclick={link.callback(|_| SingleEntryMessage::SetCover)} label="Als Titelbild"/></FlexItem>
                                })}
                            </Flex>
                        </StackItem>
                        {for self.done_message.as_ref().map(|m| html_nested! {
                            <StackItem><Alert inline=true r#type={AlertType::Success} title={m.to_string()}/></StackItem>
                        })}
                        {for self.action_error.as_ref().map(|e| html_nested! {
                            <StackItem><Alert inline=true r#type={AlertType::Danger} title={e.to_string()}/></StackItem>
                        })}
                    </Stack>
                </aside>
            }
        });
        html! {
            <div class="entry-view">
                <div class="image" ref={video_root_ref}>
                    <swiper-container ref={image_slider_ref} init="true" initial-slide="1">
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
                                <span class="over-image">{position}</span>
                                {for self.entry.as_ref().filter(|_| self.avail.edit).map(|entry| {
                                    let starred = entry.starred;
                                    html! {
                                        <Button class={if starred { "over-image star-toggle starred" } else { "over-image star-toggle" }}
                                            variant={ButtonVariant::Plain}
                                            aria_label={if starred { "Stern entfernen (Taste S)" } else { "Stern setzen (Taste S)" }}
                                            onclick={link.callback(|_| SingleEntryMessage::ToggleStar)}
                                            icon={html!{<span aria-hidden="true">{if starred { "\u{2605}" } else { "\u{2606}" }}</span>}}/>
                                    }
                                })}
                                <Button class="over-image" variant={ButtonVariant::Plain}
                                    aria_label={if self.fullscreen { "Vollbild beenden" } else { "Vollbild" }}
                                    onclick={link.callback(|_| SingleEntryMessage::ToggleFullscreen)}
                                    icon={if self.fullscreen { Icon::Compress } else { Icon::Expand }.as_html()}/>
                                <Button class="over-image info-toggle" variant={ButtonVariant::Plain} aria_label="Details ein- oder ausblenden"
                                    onclick={link.callback(|_| SingleEntryMessage::ToggleInfo)} icon={Icon::InfoCircle.as_html()}/>
                            </div>
                        </div>
                    </div>
                </div>
                {panel}
            </div>
        }
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if !first_render {
            // the slides hold the new neighbours now: show the middle one again, without animation
            if let Some(swiper) = self.swiper() {
                swiper.update();
                if swiper.active_index() != 1 {
                    swiper.jump_to(1);
                }
            }
        }
        if first_render && self.image_slider_ref.cast::<HtmlElement>().is_some() {
            // The element is replaced by a new one a moment after the first render (the web component
            // initializes itself), so a listener on the element would be lost: the events bubble to the document.
            let slide_change = ctx.link().callback(|_: Event| SingleEntryMessage::OnSlideChange);
            self.slide_change_listener = Some(gloo::events::EventListener::new(
                &gloo::utils::document(),
                "swiperslidechangetransitionend",
                move |e| slide_change.emit(e.clone()),
            ));
            // arrow keys, unless a field has the focus
            let slide = ctx.link().clone();
            self.key_listener = Some(gloo::events::EventListener::new(
                &gloo::utils::window(),
                "keydown",
                move |e| {
                    let Some(e) = e.dyn_ref::<web_sys::KeyboardEvent>() else {
                        return;
                    };
                    if e.alt_key() || e.ctrl_key() || e.meta_key() {
                        return;
                    }
                    let in_field = e
                        .target()
                        .and_then(|t| t.dyn_into::<HtmlElement>().ok())
                        .is_some_and(|t| {
                            matches!(t.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT") || t.is_content_editable()
                        });
                    if in_field {
                        return;
                    }
                    match e.key().as_str() {
                        "f" | "F" => slide.send_message(SingleEntryMessage::ToggleFullscreen),
                        "s" | "S" => slide.send_message(SingleEntryMessage::ToggleStar),
                        "ArrowRight" => slide.send_message(SingleEntryMessage::SlideNext),
                        "ArrowLeft" => slide.send_message(SingleEntryMessage::SlidePrev),
                        _ => {}
                    }
                },
            ));
            let on_change = ctx.link().callback(|_: Event| SingleEntryMessage::FullscreenChanged);
            self.fullscreen_listener = Some(gloo::events::EventListener::new(
                &gloo::utils::document(),
                "fullscreenchange",
                move |e| on_change.emit(e.clone()),
            ));
            if let Some(swiper) = self.swiper() {
                // the middle slide is the entry; setting only the index field would leave the first slide on screen
                swiper.jump_to(1);
            } else {
                error!("Cannot initialize swiper");
            }
            let id = self.album_id.clone();
            let scope = ctx.link().clone();
            spawn_local(async move {
                if let Err(e) = fetch_album_content(&scope, &id).await {
                    error!("Cannot get album list: {e}");
                }
            });
        }
    }
}

fn render_entry(option: &Option<AlbumEntry>) -> Option<VNode> {
    option.as_ref().cloned().map(|entry| {
        let key = entry.entry_id.to_string();
        if entry.is_video() {
            html!(<video::Video {key} {entry}/>)
        } else {
            html!(<Image {key} {entry}/>)
        }
    })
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
