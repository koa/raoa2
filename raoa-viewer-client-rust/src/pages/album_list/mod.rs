use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

use gloo::events::EventListener;

use log::error;
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonSize, ButtonVariant, Card, CardBody, CardTitle, Flex, FlexItem, Gallery, Progress,
    SearchInput, SpaceItems, Spinner, Stack,
};
use tokio_stream::StreamExt;
use yew::{
    html,
    html::Scope,
    html_nested,
    platform::{spawn_local, time::sleep},
    Callback, Component, Context, Html, Properties,
};
use yew_nested_router::{components::Link, prelude::RouterContext};

use crate::{
    components::image::Image,
    data::{storage::AlbumDetails, DataAccess, DataAccessError, DataFetchMessage},
    error::FrontendError,
    pages::app::routing::AppRoute,
};

#[derive(PartialEq, Properties, Debug, Default)]
pub struct AlbumListProps {
    /// the search text (`q` in the address)
    #[prop_or_default]
    pub search: Option<String>,
    /// only the albums that are kept for offline use (`offline` in the address)
    #[prop_or_default]
    pub only_offline: bool,
}

#[derive(Debug, Default)]
pub struct AlbumList {
    albums: Box<[AlbumDetails]>,
    processing: ProcessingState,
    /// the albums that are kept for offline use
    offline: HashSet<Box<str>>,
    /// albums that are being loaded: (done, total) entries
    loading: HashMap<Box<str>, (usize, usize)>,
    /// albums whose offline copy is missing something, with the reason
    failed: HashMap<Box<str>, DataAccessError>,
    /// whether the albums for offline use were brought up to date in this visit
    synced: bool,
    /// false once the page is gone: ends the timer of the refresh
    alive: Rc<Cell<bool>>,
    /// when the list was asked for last (ms), the refresh does not repeat within `MIN_REFRESH_MS`
    last_fetch: f64,
    _visible: Option<EventListener>,
    /// the connection of the live updates, as long as the page is open
    _live: Option<crate::utils::live::LiveAlbums>,
}

/// The list is asked again when the tab comes back (but not within this time) and while it stays open.
const MIN_REFRESH_MS: f64 = 30_000.0;
const REFRESH_EVERY: Duration = Duration::from_secs(300);
#[derive(Debug)]
pub enum AlbumListMessage {
    OfflineList(Box<[Box<str>]>),
    ToggleOffline(Box<str>),
    OfflineProgress(Box<str>, usize, usize),
    OfflineDone(Box<str>, Option<DataAccessError>),
    AlbumList(Box<[AlbumDetails]>),
    UpdateProgress(f64),
    StartProgress,
    DataError(DataAccessError),
    /// the tab came back or the timer ran: ask for new albums
    Refresh,
    /// the server reports a change of an album: ask at once and bring an offline copy up to date
    Live(crate::utils::live::AlbumEvent),
}

#[derive(Debug, Default)]
pub enum ProcessingState {
    #[default]
    None,
    FetchingInfinite,
    Progress(f64),
    Error(DataAccessError),
}

impl Component for AlbumList {
    type Message = AlbumListMessage;
    type Properties = AlbumListProps;

    fn create(ctx: &Context<Self>) -> Self {
        let link = ctx.link().clone();
        let visible = web_sys::window().and_then(|w| w.document()).map(|document| {
            let watched = document.clone();
            EventListener::new(&document, "visibilitychange", move |_| {
                if !watched.hidden() {
                    link.send_message(AlbumListMessage::Refresh);
                }
            })
        });
        Self {
            alive: Rc::new(Cell::new(true)),
            _visible: visible,
            ..Default::default()
        }
    }

    fn destroy(&mut self, _ctx: &Context<Self>) {
        self.alive.set(false);
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            AlbumListMessage::Refresh => {
                let now = js_sys::Date::now();
                if now - self.last_fetch < MIN_REFRESH_MS {
                    return false;
                }
                self.last_fetch = now;
                let scope = ctx.link().clone();
                spawn_local(async move {
                    if let Err(e) = fetch_albums(&scope).await {
                        error!("Cannot refresh the album list: {e}");
                    }
                });
                false
            }
            AlbumListMessage::Live(event) => {
                self.last_fetch = js_sys::Date::now();
                let scope = ctx.link().clone();
                spawn_local(async move {
                    if let Err(e) = fetch_albums(&scope).await {
                        error!("Cannot refresh the album list: {e}");
                    }
                });
                if event.kind == crate::utils::live::Kind::Modified
                    && self.offline.contains(&*event.id)
                    && !self.loading.contains_key(&*event.id)
                {
                    if let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) {
                        let id: Box<str> = event.id.as_str().into();
                        self.failed.remove(&id);
                        self.loading.insert(id.clone(), (0, 0));
                        spawn_local(cache(ctx.link().clone(), access, id));
                    }
                    return true;
                }
                false
            }
            AlbumListMessage::OfflineList(list) => {
                self.offline = list.into_vec().into_iter().collect();
                true
            }
            AlbumListMessage::ToggleOffline(id) => {
                let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) else {
                    return false;
                };
                let on = !self.offline.contains(&id);
                self.failed.remove(&id);
                if on {
                    self.offline.insert(id.clone());
                    self.loading.insert(id.clone(), (0, 0));
                    spawn_local(cache(ctx.link().clone(), access.clone(), id.clone()));
                } else {
                    self.offline.remove(&id);
                    self.loading.remove(&id);
                }
                spawn_local(async move {
                    let _ = access.set_offline(&id, on).await;
                });
                true
            }
            AlbumListMessage::OfflineProgress(id, done, total) => {
                if self.offline.contains(&id) {
                    self.loading.insert(id, (done, total));
                }
                true
            }
            AlbumListMessage::OfflineDone(id, error) => {
                self.loading.remove(&id);
                match error {
                    Some(error) => {
                        error!("Cannot load album {id} for offline use: {error}");
                        if matches!(error, DataAccessError::NotEnoughSpace { .. }) {
                            // nothing was loaded: the album does not stay marked
                            self.offline.remove(&id);
                            if let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) {
                                let id = id.clone();
                                spawn_local(async move {
                                    let _ = access.set_offline(&id, false).await;
                                });
                            }
                        }
                        self.failed.insert(id, error);
                    }
                    None => {
                        self.failed.remove(&id);
                    }
                }
                true
            }
            AlbumListMessage::AlbumList(mut response) => {
                response.sort_by(|a, b| a.timestamp().cmp(&b.timestamp()).reverse());
                self.albums = response;
                self.processing = ProcessingState::None;
                if !self.synced {
                    self.synced = true;
                    // bring the albums for offline use up to date (what is cached already is skipped)
                    if let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) {
                        let scope = ctx.link().clone();
                        let ids: Box<[Box<str>]> = self.offline.iter().cloned().collect();
                        for id in ids.iter() {
                            self.loading.insert(id.clone(), (0, 0));
                        }
                        spawn_local(async move {
                            for id in ids.into_vec() {
                                cache(scope.clone(), access.clone(), id).await;
                            }
                        });
                    }
                }
                true
            }
            AlbumListMessage::UpdateProgress(v) => {
                self.processing = ProcessingState::Progress(v);
                true
            }
            AlbumListMessage::StartProgress => {
                self.processing = ProcessingState::FetchingInfinite;
                true
            }
            AlbumListMessage::DataError(error) => {
                self.processing = ProcessingState::Error(error);
                true
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let indicator = match &self.processing {
            ProcessingState::None => html! {},
            ProcessingState::FetchingInfinite => html! {<Spinner/>},
            ProcessingState::Progress(value) => {
                html! {<Progress description="Lade Album Daten" {value}/>}
            }
            ProcessingState::Error(error) => error.render_error_message(),
        };
        let search = ctx.props().search.clone().unwrap_or_default();
        let only_offline = ctx.props().only_offline.then_some(true);
        let offline_filter = {
            let router = ctx
                .link()
                .context::<RouterContext<AppRoute>>(Callback::from(|_| {}))
                .map(|(c, _)| c);
            let search = ctx.props().search.clone();
            let chip = |label: &str, value: Option<bool>, active: bool| {
                let router = router.clone();
                let search = search.clone();
                let onclick = Callback::from(move |_| {
                    if let Some(router) = &router {
                        router.replace(AppRoute::Albums {
                            search: search.clone(),
                            only_offline: value,
                        });
                    }
                });
                html_nested! {
                    <FlexItem><Button variant={if active { ButtonVariant::Primary } else { ButtonVariant::Secondary }}
                        size={ButtonSize::Small} {onclick} label={label.to_string()}/></FlexItem>
                }
            };
            html! {
                <Flex space_items={[SpaceItems::Small]}>
                    {for [chip("Alle", None, only_offline.is_none()), chip("Offline", Some(true), only_offline.is_some())]}
                </Flex>
            }
        };
        let onchange = {
            let router = ctx
                .link()
                .context::<RouterContext<AppRoute>>(Callback::from(|_| {}))
                .map(|(c, _)| c);
            Callback::from(move |text: String| {
                if let Some(router) = router.clone() {
                    let search = Some(text).filter(|t| !t.is_empty());
                    router.replace(AppRoute::Albums { search, only_offline });
                }
            })
        };
        let needle = search.to_lowercase();
        let albums: Vec<&AlbumDetails> = self
            .albums
            .iter()
            .filter(|album| needle.is_empty() || album.name().to_lowercase().contains(&needle))
            .filter(|album| !ctx.props().only_offline || self.offline.contains(&*album.id))
            .collect();
        let empty = (albums.is_empty() && matches!(self.processing, ProcessingState::None))
            .then(|| html! {<p>{"Kein Album gefunden."}</p>});
        html! {
            <div class="pf-v6-u-p-md"><Stack gutter=true>
                <div class="album-search"><SearchInput value={search} {onchange} placeholder="Album suchen"/></div>
                <crate::components::access::AccessCard/>
                {offline_filter}
                {for self.failed.iter().filter(|(_, e)| matches!(e, DataAccessError::NotEnoughSpace { .. })).map(|(id, e)| {
                    let name = self.albums.iter().find(|a| *a.id == **id).map(|a| a.name().to_string()).unwrap_or_default();
                    html!(<Alert inline=true r#type={AlertType::Warning} title={format!("{name} bleibt nicht offline. {e}")}/>)
                })}
                {indicator}
                <Gallery gutter=true>
                    {for albums.into_iter().map(|album| {
                        let meta = [
                            album.timestamp().map(|t| crate::utils::locale::date(t.as_ref().timestamp_millis())),
                            Some(format!("{} Medien", album.entry_count())),
                        ]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ");
                        let to = AppRoute::album(album.id.to_string(), Default::default());
                        let cover = album.title_image.as_ref().map(|entry| {
                            let entry = entry.clone();
                            html!(<div class="album-cover"><Image {entry} rendered=true/></div>)
                        });
                        let id: Box<str> = album.id.clone();
                        let is_offline = self.offline.contains(&id);
                        let state = match (is_offline, self.loading.get(&id)) {
                            (false, _) => "Offline laden".to_string(),
                            (true, Some((done, total))) if *total > 0 => format!("Lade {done}/{total} …"),
                            (true, Some(_)) => "Lade …".to_string(),
                            (true, None) if self.failed.contains_key(&id) => "Unvollständig – erneut laden".to_string(),
                            (true, None) => "Offline bereit ✓".to_string(),
                        };
                        let toggle = {
                            let id = id.clone();
                            ctx.link().callback(move |_| AlbumListMessage::ToggleOffline(id.clone()))
                        };
                        html! {
                            <div class="album-card" key={id.to_string()}>
                                <Link<AppRoute> {to} class="album-link">
                                    <Card full_height=true>
                                        {cover}
                                        <CardTitle>{album.name()}</CardTitle>
                                        <CardBody>{meta}</CardBody>
                                    </Card>
                                </Link<AppRoute>>
                                <div class="album-offline" title={self.failed.get(&id).map(|e| e.to_string())}>
                                    <Button variant={if is_offline { ButtonVariant::Primary } else { ButtonVariant::Secondary }}
                                        size={ButtonSize::Small} onclick={toggle} label={state}/>
                                </div>
                            </div>
                        }
                    })}
                </Gallery>
                {empty}
            </Stack></div>
        }
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render {
            self.last_fetch = js_sys::Date::now();
            if let Some((access, _)) = ctx.link().context::<Rc<DataAccess>>(Default::default()) {
                self._live = Some(crate::utils::live::LiveAlbums::start(
                    access,
                    ctx.link().callback(AlbumListMessage::Live),
                ));
            }
            let (alive, link) = (self.alive.clone(), ctx.link().clone());
            spawn_local(async move {
                loop {
                    sleep(REFRESH_EVERY).await;
                    if !alive.get() {
                        break;
                    }
                    let visible = web_sys::window()
                        .and_then(|w| w.document())
                        .is_some_and(|d| !d.hidden());
                    if visible {
                        link.send_message(AlbumListMessage::Refresh);
                    }
                }
            });
            let scope = ctx.link().clone();
            spawn_local(async move {
                if let Some((access, _)) = scope.context::<Rc<DataAccess>>(Default::default()) {
                    if let Ok(list) = access.offline_albums().await {
                        scope.send_message(AlbumListMessage::OfflineList(list));
                    }
                }
                scope.send_message(AlbumListMessage::StartProgress);
                if let Err(e) = fetch_albums(&scope).await {
                    error!("Cannot get album list: {e}");
                }
            });
        }
    }
}
async fn fetch_albums(scope: &Scope<AlbumList>) -> Result<(), FrontendError> {
    let (access, _) = scope
        .context::<Rc<DataAccess>>(Default::default())
        .expect("Context missing");
    let mut album_stream = access.fetch_albums_interactive();
    while let Some(msg) = album_stream.next().await {
        match msg {
            DataFetchMessage::Data(data) => {
                scope.send_message(AlbumListMessage::AlbumList(data));
            }
            DataFetchMessage::Progress(p) => scope.send_message(AlbumListMessage::UpdateProgress(p)),
            DataFetchMessage::Error(error) => {
                scope.send_message(AlbumListMessage::DataError(error));
            }
        }
    }
    Ok(())
}

/// Loads an album for offline use and reports the progress to the list.
async fn cache(scope: Scope<AlbumList>, access: Rc<DataAccess>, id: Box<str>) {
    let progress_scope = scope.clone();
    let progress_id = id.clone();
    let result = access
        .cache_album(&id, move |done, total| {
            progress_scope.send_message(AlbumListMessage::OfflineProgress(progress_id.clone(), done, total))
        })
        .await;
    scope.send_message(AlbumListMessage::OfflineDone(id, result.err()));
}
