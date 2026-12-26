use chrono::{Local, TimeZone, Utc};
use gloo::{
    file::ObjectUrl,
    storage::{LocalStorage, Storage},
};
use log::{debug, error, info, warn};
use lru::LruCache;
use ordered_float::OrderedFloat;
use patternfly_yew::prelude::{Alert, AlertGroup, AlertType};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fmt::{Debug, Formatter},
    num::NonZero,
    ops::Deref,
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use thiserror::Error;
use tokio::sync::{mpsc, watch, Mutex, MutexGuard};
use tokio_stream::{wrappers::ReceiverStream, Stream, StreamExt};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{window, Blob, Cache, Navigator, Response, Window};
use yew::{html, platform::spawn_local, AttrValue, Html};

use crate::{
    data::{
        server_api::{
            fetch_blob,
            graphql::{
                model::{
                    album_content, all_album_versions, get_album_details,
                    get_album_details::GetAlbumDetailsAlbumByIdLabels, mutate, set_stars, starred_entries,
                    AlbumContent, AllAlbumVersions, DateTime, GetAlbumDetails, Mutate, SetStars, StarredEntries,
                },
                query, GraphqlAccessError,
            },
            thumbnail_url,
        },
        session::UserSessionData,
        storage::{AlbumDetails, AlbumEntry, EntryKey, PendingKeyword, PendingStar, StorageAccess, StorageError},
    },
    error::FrontendError,
    login::LoginProvider,
};

pub mod server_api;
pub mod session;
pub mod storage;
#[derive(Clone)]
pub struct MediaUrl(ObjectUrl);

impl Deref for MediaUrl {
    type Target = ObjectUrl;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl From<ObjectUrl> for MediaUrl {
    fn from(value: ObjectUrl) -> Self {
        MediaUrl(value)
    }
}

impl PartialEq for MediaUrl {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_string().eq(&other.0.to_string())
    }
}

impl Debug for MediaUrl {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "MediaUrl: {}", &*self.0)
    }
}

/// Whether the user has to sign in. The data access sets `Required` when a request needs a valid session and there
/// is none; the sign-in window shows itself then. The state goes back to `Idle` after the sign-in or when the user
/// closes the window (the data access then continues with the stored data only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginState {
    Idle,
    Required,
}

/// Key of the token in the local storage.
const JWT_KEY: &str = "jwt";

/// An `AlbumEntry` from an entry of a GraphQL answer (each query has its own generated type with the same fields).
macro_rules! album_entry {
    ($album_id:expr, $entry_id:expr, $entry:expr, $starred:expr) => {{
        let entry = $entry;
        AlbumEntry {
            album_id: $album_id,
            entry_id: $entry_id,
            name: entry.name.clone().unwrap_or_default().into_boxed_str(),
            target_width: entry.target_width.map(|i| i as u32).unwrap_or_default(),
            target_height: entry.target_height.map(|i| i as u32).unwrap_or_default(),
            created: entry.created.clone(),
            keywords: entry.keywords.iter().map(|kw| kw.clone().into_boxed_str()).collect(),
            camera_model: entry.camera_model.clone().map(|s| s.into_boxed_str()),
            exposure_time: entry
                .exposure_time
                .map(|v| Duration::from_secs_f32(v as f32).as_nanos() as u64),
            f_number: entry.f_number.map(|v| OrderedFloat(v as f32)),
            focal_length_35: entry.focal_length35.map(|v| OrderedFloat(v as f32)),
            iso_speed_ratings: entry.iso_speed_ratings.map(|v| OrderedFloat(v as f32)),
            content_type: entry.content_type.clone().map(|t| t.into_boxed_str()),
            starred: $starred,
        }
    }};
}

/// The starred photos of one album (page "Meine Sterne").
#[derive(Clone, Debug, PartialEq)]
pub struct StarredAlbum {
    pub album_id: Box<str>,
    pub name: Box<str>,
    pub entries: Rc<[AlbumEntry]>,
}

#[derive(Debug)]
pub struct DataAccess {
    storage: Mutex<StorageAccess>,
    login_data: watch::Receiver<Option<UserSessionData>>,
    login_data_updater: mpsc::Sender<Option<UserSessionData>>,
    login_state: watch::Sender<LoginState>,
    /// The user closed the sign-in window: requests do not open it again until the user asks for it.
    login_dismissed: Cell<bool>,
    providers: Vec<LoginProvider>,
    cache_storage: Cache,
    thumbnails: Mutex<LruCache<Box<str>, Arc<Mutex<MediaUrl>>>>,
    /// limits the pictures that are fetched at the same time
    thumbnail_slots: tokio::sync::Semaphore,
    /// sends the waiting stars a few seconds after the last change (one commit for a row of clicks)
    star_timer: RefCell<Option<gloo::timers::callback::Timeout>>,
    /// one sending of the stars at a time
    star_sending: Mutex<()>,
}

/// How long after the last click the stars are sent.
const STAR_DELAY_MS: u32 = 3_000;

impl PartialEq for DataAccess {
    fn eq(&self, other: &Self) -> bool {
        *self.login_data.borrow() == *other.login_data.borrow()
    }
}

impl DataAccess {
    pub async fn new(providers: Vec<LoginProvider>) -> Result<Rc<DataAccess>, DataAccessError> {
        let caches = JsFuture::from(window().unwrap().caches().unwrap().open("thumbnails"))
            .await
            .unwrap()
            .into();
        let (watch_sender, login_data) = watch::channel(None);
        let (login_data_updater, mut ch_receiver) = mpsc::channel(3);
        spawn_local(async move {
            while let Some(data) = ch_receiver.recv().await {
                if let Err(e) = watch_sender.send(data) {
                    error!("Cannot send message {}", e);
                    break;
                }
            }
        });
        Ok(Rc::new(Self {
            storage: Mutex::new(StorageAccess::new().await.map_err(DataAccessError::Initialization)?),
            login_data,
            login_data_updater,
            login_state: watch::channel(LoginState::Idle).0,
            login_dismissed: Cell::new(false),
            providers,
            cache_storage: caches,
            thumbnail_slots: tokio::sync::Semaphore::new(6),
            thumbnails: Mutex::new(LruCache::new(NonZero::new(100).expect("should be bigger than 0"))),
            star_timer: RefCell::new(None),
            star_sending: Mutex::new(()),
        }))
    }

    pub async fn storage(&self) -> MutexGuard<'_, StorageAccess> {
        self.storage.lock().await
    }
    pub fn login_data(&self) -> &watch::Receiver<Option<UserSessionData>> {
        &self.login_data
    }
    /// The providers the user can sign in with.
    pub fn providers(&self) -> &[LoginProvider] {
        &self.providers
    }
    pub fn login_state(&self) -> watch::Receiver<LoginState> {
        self.login_state.subscribe()
    }
    /// Shows the sign-in window (also when no request needs a session).
    pub fn request_login(&self) {
        self.login_dismissed.set(false);
        self.login_state.send_replace(LoginState::Required);
    }
    /// Closes the sign-in window without signing in.
    pub fn dismiss_login(&self) {
        self.login_dismissed.set(true);
        self.login_state.send_replace(LoginState::Idle);
    }
    /// Takes over the token of a successful sign-in.
    pub async fn update_token(&self, token: impl Into<Box<str>>) {
        debug!("Update token");
        let token = token.into();
        if let Err(e) = LocalStorage::set(JWT_KEY, token.clone()) {
            error!("Cannot update locale storage: {e}");
        }
        let data = UserSessionData::new(token);
        if let Err(e) = self.login_data_updater.send(Some(data)).await {
            error!("Channel closed: {e}");
        }
        self.login_state.send_replace(LoginState::Idle);
    }
    /// Looks at the stored token again, e.g. after another tab signed in or the page came back from the
    /// browser cache; a valid token closes the sign-in window.
    pub async fn refresh_session(&self) {
        if self.stored_session().await.is_some() {
            self.login_state.send_replace(LoginState::Idle);
        }
    }
    /// A graphql call; if the server refuses the token (it looked valid here), the session is dropped, the user signs in
    /// again and the call is repeated once with the new token.
    async fn query_signed_in<Q>(
        &self,
        token: &str,
        variables: Q::Variables,
    ) -> Result<Q::ResponseData, GraphqlAccessError<Q>>
    where
        Q: graphql_client::GraphQLQuery,
        Q::Variables: Clone,
    {
        match query::<Q>(token, variables.clone()).await {
            Err(error) if error.is_unauthorized() => {
                warn!("The server refused the token, signing in again");
                self.logout().await;
                self.login_dismissed.set(false);
                match self.valid_token_str().await {
                    Some(new_token) => query::<Q>(&new_token, variables).await,
                    None => Err(error),
                }
            }
            other => other,
        }
    }
    pub async fn logout(&self) {
        LocalStorage::delete(JWT_KEY);
        if let Err(e) = self.login_data_updater.send(None).await {
            error!("Channel closed: {e}");
        }
    }

    pub fn fetch_albums_interactive(self: Rc<Self>) -> impl Stream<Item = DataFetchMessage<Box<[AlbumDetails]>>> {
        let (tx, rx) = mpsc::channel(10);

        spawn_local(async move {
            match self.do_fetch_albums_interactive(tx.clone()).await {
                Err(DoFetchError::ExternalError(e)) => {
                    tx.send(DataFetchMessage::Error(e)).await.expect("Cannot send message");
                }
                Err(DoFetchError::StreamError(e)) => {
                    error!("Cannot send message: {e}");
                }
                Ok(()) => {}
            };
        });
        ReceiverStream::new(rx)
    }
    /// The token to send to the rest api of the viewer (the import), `None` without a valid session.
    pub async fn bearer_token(&self) -> Option<Box<str>> {
        self.valid_token_str().await
    }
    /// The token for the connection of a subscription (`None` when nobody is signed in).
    pub async fn live_token(&self) -> Option<Box<str>> {
        self.valid_token_str().await
    }
    async fn valid_token_str(&self) -> Option<Box<str>> {
        self.valid_user_session()
            .await
            .map(|s| s.jwt().to_string().into_boxed_str())
    }

    async fn do_fetch_albums_interactive(
        &self,
        tx: mpsc::Sender<DataFetchMessage<Box<[AlbumDetails]>>>,
    ) -> Result<(), DoFetchError<Box<[AlbumDetails]>>> {
        let stored_albums = self
            .storage()
            .await
            .list_albums()
            .await
            .map_err(DataAccessError::FetchAlbum)?;
        debug!("Found {} albums", stored_albums.len());
        tx.send(DataFetchMessage::Data(stored_albums.clone())).await?;
        if let Some(token) = self.valid_token_str().await {
            let mut existing_albums = stored_albums.iter().map(|e| (e.id(), e)).collect::<HashMap<_, _>>();
            let responses = self
                .query_signed_in::<AllAlbumVersions>(&token, all_album_versions::Variables {})
                .await?;
            let album_count = responses.list_albums.len();
            let mut all_albums = Vec::with_capacity(album_count);
            for (idx, album) in responses.list_albums.iter().enumerate() {
                if let Some(found_entry) = existing_albums
                    .remove(album.id.as_str())
                    .filter(|entry| Some(entry.version()) == album.version.as_deref())
                {
                    all_albums.push(found_entry.clone());
                } else {
                    tx.send(DataFetchMessage::Progress(idx as f64 / album_count as f64))
                        .await?;
                    let album_id = &album.id;
                    let fetched = self.fetch_album_by_id(&token, album_id).await?;
                    if let Some(entry) = fetched {
                        all_albums.push(entry);
                    }
                }
            }
            tx.send(DataFetchMessage::Data(all_albums.into_boxed_slice())).await?;
            for id in existing_albums.keys() {
                info!("Album disabppeared: {id}");
                self.storage()
                    .await
                    .remove_album(id)
                    .await
                    .map_err(DataAccessError::FetchAlbum)?;
            }
        }
        Ok(())
    }

    /// Reads the details of an album from the server again and stores them (title, labels, cover).
    /// Returns the details the server gives now.
    pub async fn refresh_album_details(&self, album_id: &str) -> Result<Option<AlbumDetails>, DataAccessError> {
        if let Some(token) = self.valid_token_str().await {
            return self.fetch_album_by_id(token.as_ref(), album_id).await;
        }
        Ok(None)
    }

    async fn fetch_album_by_id(&self, token: &str, album_id: &str) -> Result<Option<AlbumDetails>, DataAccessError> {
        let details = self
            .query_signed_in::<GetAlbumDetails>(
                token,
                get_album_details::Variables {
                    album_id: album_id.to_string(),
                },
            )
            .await?;
        let fetched = if let Some(album_data) = details.album_by_id {
            let mut fnch_album_id = None;
            let mut timescoring_event = None;
            for GetAlbumDetailsAlbumByIdLabels {
                label_name,
                label_value,
            } in album_data.labels
            {
                match label_name.as_str() {
                    "fnch-competition-id" => fnch_album_id = Some(label_value.into_boxed_str()),
                    "timescoring-event" => timescoring_event = Some(label_value.into_boxed_str()),
                    _ => {}
                }
            }
            let title_entry = album_data.title_entry.map(|e| AlbumEntry {
                album_id: album_id.to_string().into_boxed_str(),
                entry_id: e.id.into_boxed_str(),
                name: e.name.map(|name| name.into_boxed_str()).unwrap_or_default(),
                target_width: e.target_width.unwrap_or_default() as u32,
                target_height: e.target_height.unwrap_or_default() as u32,
                created: e.created,
                keywords: e.keywords.into_iter().map(|k| k.into_boxed_str()).collect(),
                camera_model: e.camera_model.map(|s| s.into_boxed_str()),
                exposure_time: e
                    .exposure_time
                    .map(|v| Duration::from_secs_f32(v as f32).as_nanos() as u64),
                f_number: e.f_number.map(|v| OrderedFloat(v as f32)),
                focal_length_35: e.focal_length35.map(|v| OrderedFloat(v as f32)),
                iso_speed_ratings: e.iso_speed_ratings.map(|v| OrderedFloat(v as f32)),
                content_type: None,
                starred: false,
            });
            if let Some(version) = album_data.version {
                let entry = AlbumDetails::new(
                    album_data.id.into_boxed_str(),
                    album_data.name.unwrap_or_default().into_boxed_str(),
                    version.into_boxed_str(),
                    album_data.album_time,
                    album_data.entry_count.map(|i| i as u32).unwrap_or(0),
                    fnch_album_id, /* std::option::Option<Box<str>> */
                    timescoring_event,
                    title_entry,
                );
                self.storage()
                    .await
                    .store_album(entry.clone())
                    .await
                    .map_err(DataAccessError::StoreAlbum)?;
                Some(entry)
            } else {
                None
            }
        } else {
            None
        };
        Ok(fetched)
    }

    pub async fn album_data(&self, id: &str) -> Result<Option<AlbumDetails>, DataAccessError> {
        let data = self
            .storage()
            .await
            .get_album_by_id(id)
            .await
            .map_err(DataAccessError::FetchAlbum)?;
        if data.is_some() {
            return Ok(data);
        }
        if let Some(token) = self.valid_token_str().await {
            self.fetch_album_by_id(token.as_ref(), id).await
        } else {
            Ok(None)
        }
    }
    pub async fn album_entry_data(
        self: Rc<Self>,
        album_id: &str,
        entry_id: &str,
    ) -> Result<Option<AlbumEntry>, DataAccessError> {
        let data = self
            .storage()
            .await
            .get_album_entry(entry_id)
            .await
            .map_err(DataAccessError::FetchAlbum)?;
        if data.is_some() {
            return Ok(data);
        }
        let mut stream = self.clone().fetch_album_content_interactive(album_id);
        while let Some(msg) = stream.next().await {
            match msg {
                DataFetchMessage::Progress(_) => {}
                DataFetchMessage::Data(data) => {
                    if let Some(found_entry) = data.iter().find(|e| e.entry_id.as_ref() == entry_id).cloned() {
                        return Ok(Some(found_entry));
                    }
                }
                DataFetchMessage::Error(error) => {
                    return Err(error);
                }
            }
        }
        Ok(None)
    }
    /// The stored session if it is still valid.
    async fn stored_session(&self) -> Option<UserSessionData> {
        let token = LocalStorage::get::<Box<str>>(JWT_KEY).ok()?;
        let session = UserSessionData::new(token);
        if !session.is_token_valid() {
            return None;
        }
        if self.login_data.borrow().as_ref() != Some(&session) {
            if let Err(e) = self.login_data_updater.send(Some(session.clone())).await {
                error!("Cannot login: {e}");
            }
        }
        Some(session)
    }
    /// A valid session; asks the user to sign in if there is none. `None` if offline or if the user closed the
    /// sign-in window.
    async fn valid_user_session(&self) -> Option<UserSessionData> {
        if let Some(session) = self.stored_session().await {
            return Some(session);
        }
        let online = window()
            .as_ref()
            .map(Window::navigator)
            .as_ref()
            .map(Navigator::on_line)
            .unwrap_or(false);
        if !online || self.login_dismissed.get() {
            return None;
        }
        self.login_state.send_replace(LoginState::Required);
        let mut state = self.login_state.subscribe();
        if let Err(e) = state.wait_for(|state| *state == LoginState::Idle).await {
            error!("Cannot wait for the sign-in: {e}");
            return None;
        }
        // the sign-in has stored the token before it ended the request
        self.stored_session().await
    }
    /// Any graphql query or mutation of the administration pages. Errors come back as text.
    pub async fn graphql<Q>(&self, variables: Q::Variables) -> Result<Q::ResponseData, DataAccessError>
    where
        Q: graphql_client::GraphQLQuery,
        Q::Variables: Clone,
    {
        let token = self.valid_token_str().await.ok_or(DataAccessError::NotSignedIn)?;
        self.query_signed_in::<Q>(&token, variables)
            .await
            .map_err(|e| DataAccessError::Query(e.to_string().into()))
    }
    /// Forgets the loaded albums, entries and pictures (not the changes that wait for "Speichern").
    pub async fn clear_cached_data(&self) -> Result<(), DataAccessError> {
        self.storage()
            .await
            .clear_cached_albums()
            .await
            .map_err(DataAccessError::StoreAlbum)?;
        self.thumbnails.lock().await.clear();
        let keys = JsFuture::from(self.cache_storage.keys())
            .await
            .map_err(|e| DataAccessError::Browser(format!("{e:?}").into()))?;
        for key in js_sys::Array::from(&keys).iter() {
            let _ = JsFuture::from(self.cache_storage.delete_with_request(&key.unchecked_into())).await;
        }
        Ok(())
    }
    /// The albums that the user keeps for offline use.
    pub async fn offline_albums(&self) -> Result<Box<[Box<str>]>, DataAccessError> {
        self.storage()
            .await
            .list_offline()
            .await
            .map_err(DataAccessError::FetchAlbum)
    }
    pub async fn set_offline(&self, album_id: &str, offline: bool) -> Result<(), DataAccessError> {
        self.storage()
            .await
            .set_offline(album_id, offline)
            .await
            .map_err(DataAccessError::StoreAlbum)
    }
    /// Loads what the album views need without a connection: the entries and, of every photo, the small preview of
    /// the grid and the one of the screen size (the same sizes `Image` asks for, so they are found in the cache).
    /// `progress(done, total)` is called after each entry; what is cached already is skipped quickly.
    pub async fn cache_album(
        self: Rc<Self>,
        album_id: &str,
        progress: impl Fn(usize, usize),
    ) -> Result<(), DataAccessError> {
        let mut entries = self
            .storage()
            .await
            .list_album_entries(album_id)
            .await
            .map_err(DataAccessError::FetchAlbum)?;
        if entries.is_empty() {
            let mut stream = self.clone().fetch_album_content_interactive(album_id);
            while let Some(message) = stream.next().await {
                match message {
                    DataFetchMessage::Data(data) => entries = data,
                    DataFetchMessage::Error(error) => return Err(error),
                    DataFetchMessage::Progress(_) => {}
                }
            }
        }
        let screen = web_sys::window()
            .and_then(|w| w.screen().ok())
            .map(|s| s.width().unwrap_or(0).max(s.height().unwrap_or(0)).max(0) as u16)
            .unwrap_or(0)
            .max(100);
        let sizes = [
            crate::components::image::find_target_length((screen / 8).max(25)),
            crate::components::image::find_target_length(screen),
        ];
        let total = entries.len();
        // the previews that are in the cache already do not need space again: count only the missing photos
        let mut missing = 0;
        for entry in entries.iter() {
            let path = thumbnail_url(&entry.album_id, &entry.entry_id, Some(sizes[1]));
            let found = JsFuture::from(self.cache_storage.match_with_str(&path)).await;
            if found.map(|f| f.is_undefined()).unwrap_or(true) {
                missing += 1;
            }
        }
        info!("Offline copy of {album_id}: {missing} of {total} photos missing");
        if let Some((used, quota)) = crate::utils::storage::storage_estimate().await {
            use crate::utils::storage::album_bytes;
            let needed = album_bytes(missing, &sizes);
            let free = (quota - used).max(0.0);
            if needed > free {
                return Err(DataAccessError::NotEnoughSpace { missing, needed, free });
            }
        }
        let mut failed = 0;
        let mut last_error = None;
        for (index, entry) in entries.iter().enumerate() {
            for size in sizes {
                // the object url is dropped at once: only the cache entry counts; one broken preview does not stop the album
                if let Err(e) = self.fetch_thumbnail(entry, Some(size)).await {
                    failed += 1;
                    last_error = Some(e.to_string().into_boxed_str());
                }
            }
            progress(index + 1, total);
        }
        if let (true, Some(last)) = (failed > 0, last_error) {
            return Err(DataAccessError::PreviewsMissing { count: failed, last });
        }
        Ok(())
    }
    /// The file of the entry: the original of a photo, a video converted to `video_length` pixels.
    pub async fn download_blob(&self, entry: &AlbumEntry, video_length: u16) -> Result<web_sys::Blob, DataAccessError> {
        let token = self.valid_token_str().await.ok_or(DataAccessError::NotSignedIn)?;
        let url = if entry.is_video() {
            server_api::video_url(&entry.album_id, &entry.entry_id, video_length)
        } else {
            server_api::original_url(&entry.album_id, &entry.entry_id)
        };
        let response = fetch_blob(&token, &url)
            .await
            .map_err(|e| DataAccessError::Network(e.to_string().into()))?;
        let blob = response
            .blob()
            .map_err(|e| DataAccessError::Browser(format!("{e:?}").into()))?;
        JsFuture::from(blob)
            .await
            .map_err(|e| DataAccessError::Browser(format!("{e:?}").into()))?
            .dyn_into::<web_sys::Blob>()
            .map_err(|e| DataAccessError::Browser(format!("{e:?}").into()))
    }
    /// The photos of the presentation (`(album id, entry id)`).
    pub async fn diashow(&self) -> Result<Box<[EntryKey]>, DataAccessError> {
        self.storage()
            .await
            .list_diashow()
            .await
            .map_err(DataAccessError::FetchAlbum)
    }
    pub async fn add_diashow(&self, entries: &[EntryKey]) -> Result<(), DataAccessError> {
        self.storage()
            .await
            .add_diashow(entries)
            .await
            .map_err(DataAccessError::FetchAlbum)
    }
    pub async fn remove_diashow(&self, entries: &[EntryKey]) -> Result<(), DataAccessError> {
        self.storage()
            .await
            .remove_diashow(entries)
            .await
            .map_err(DataAccessError::FetchAlbum)
    }
    /// The tag changes of an album that wait for "Speichern".
    pub async fn pending_keywords(&self, album_id: &str) -> Result<Box<[PendingKeyword]>, DataAccessError> {
        self.storage()
            .await
            .list_pending_keywords(album_id)
            .await
            .map_err(DataAccessError::FetchAlbum)
    }
    pub async fn change_pending_keywords(
        &self,
        store: Box<[PendingKeyword]>,
        delete: Box<[Box<str>]>,
    ) -> Result<(), DataAccessError> {
        let storage = self.storage().await;
        storage
            .store_pending_keywords(store.into_vec())
            .await
            .map_err(DataAccessError::StoreAlbum)?;
        storage
            .delete_pending_keywords(delete)
            .await
            .map_err(DataAccessError::StoreAlbum)
    }
    /// Sets or takes away the star of entries (only editors: the server refuses it for others). The wish is stored at
    /// once (also offline) and sent a few seconds after the last change, together with the ones that follow.
    pub async fn set_stars(
        self: &Rc<Self>,
        album_id: &str,
        entry_ids: &[Box<str>],
        starred: bool,
    ) -> Result<(), DataAccessError> {
        let seq = js_sys::Date::now() as u64;
        let changes: Box<[PendingStar]> = entry_ids
            .iter()
            .map(|entry_id| PendingStar::new(album_id, entry_id, starred, seq))
            .collect();
        self.storage()
            .await
            .store_pending_stars(&changes)
            .await
            .map_err(DataAccessError::StoreAlbum)?;
        self.send_stars_later(STAR_DELAY_MS);
        Ok(())
    }
    /// The stars of the signed-in person in a year (local time), by album in the order of their first photo. The
    /// waiting stars are sent first, so that a star of a moment ago is part of the answer; a removal that cannot be
    /// sent yet still hides its photo.
    pub async fn fetch_starred(&self, year: i32) -> Result<Box<[StarredAlbum]>, DataAccessError> {
        if let Err(error) = self.send_stars().await {
            warn!("The stars stay on this device for now: {error}");
        }
        let start_of = |year: i32| {
            Local
                .with_ymd_and_hms(year, 1, 1, 0, 0, 0)
                .earliest()
                .map(|time| DateTime::from(time.with_timezone(&Utc)))
        };
        let token = self.valid_token_str().await.ok_or(DataAccessError::NotSignedIn)?;
        let variables = starred_entries::Variables {
            from: start_of(year),
            until: start_of(year + 1),
        };
        let answer = self
            .query_signed_in::<StarredEntries>(&token, variables)
            .await
            .map_err(DataAccessError::GraphqlStarredEntries)?;
        let removed: HashSet<(Box<str>, Box<str>)> = self
            .storage()
            .await
            .list_pending_stars(None)
            .await
            .map_err(DataAccessError::FetchAlbum)?
            .into_vec()
            .into_iter()
            .filter(|p| !p.starred)
            .map(|p| (p.album_id, p.entry_id))
            .collect();
        let mut albums: Vec<(Box<str>, Box<str>, Vec<AlbumEntry>)> = Vec::new();
        let mut index: HashMap<Box<str>, usize> = HashMap::new();
        for entry in &answer.starred_entries {
            let Some(album) = &entry.album else { continue };
            let album_id: Box<str> = album.id.as_str().into();
            let entry_id: Box<str> = entry.id.as_str().into();
            if removed.contains(&(album_id.clone(), entry_id.clone())) {
                continue;
            }
            let position = *index.entry(album_id.clone()).or_insert_with(|| {
                albums.push((
                    album_id.clone(),
                    album.name.clone().unwrap_or_default().into(),
                    Vec::new(),
                ));
                albums.len() - 1
            });
            albums[position].2.push(album_entry!(album_id, entry_id, entry, true));
        }
        let ids = albums
            .iter()
            .flat_map(|(_, _, entries)| entries.iter().map(|e| &*e.entry_id));
        if let Err(error) = self.storage().await.mark_starred(ids).await {
            warn!("Cannot store the stars: {error}");
        }
        Ok(albums
            .into_iter()
            .map(|(album_id, name, entries)| StarredAlbum {
                album_id,
                name,
                entries: entries.into(),
            })
            .collect())
    }
    /// Sends the waiting stars after `delay` milliseconds (a later call starts the wait again).
    pub fn send_stars_later(self: &Rc<Self>, delay: u32) {
        let access = self.clone();
        let timer = gloo::timers::callback::Timeout::new(delay, move || {
            spawn_local(async move {
                if let Err(error) = access.send_stars().await {
                    warn!("The stars stay on this device for now: {error}");
                }
            });
        });
        self.star_timer.replace(Some(timer));
    }
    /// Sends the waiting stars of all albums (one `setStars` per album). Without a session or a network they wait
    /// for the next time; a star the server refuses (no right any more) is dropped, the next load of the album shows
    /// the stars of the server.
    pub async fn send_stars(&self) -> Result<(), DataAccessError> {
        let _sending = self.star_sending.lock().await;
        let pending = self
            .storage()
            .await
            .list_pending_stars(None)
            .await
            .map_err(DataAccessError::FetchAlbum)?;
        if pending.is_empty() {
            return Ok(());
        }
        let Some(token) = self.valid_token_str().await else {
            return Err(DataAccessError::NotSignedIn);
        };
        let mut by_album: HashMap<Box<str>, Vec<PendingStar>> = HashMap::new();
        for change in pending.into_vec() {
            by_album.entry(change.album_id.clone()).or_default().push(change);
        }
        for (album_id, changes) in by_album {
            let (add, remove): (Vec<_>, Vec<_>) = changes.iter().partition(|c| c.starred);
            let variables = set_stars::Variables {
                album_id: album_id.to_string(),
                add: add.iter().map(|c| c.entry_id.to_string()).collect(),
                remove: remove.iter().map(|c| c.entry_id.to_string()).collect(),
            };
            let answer = self.query_signed_in::<SetStars>(&token, variables).await;
            let taken = match answer {
                Ok(response) => {
                    if response.set_stars.is_none() {
                        warn!("The server refused the stars of album {album_id}");
                    }
                    true
                }
                // an entry that is gone, an album without the right: sending it again would fail again
                Err(error) if error.is_refused() => {
                    warn!("The server refused the stars of album {album_id}: {error}");
                    true
                }
                Err(error) => return Err(DataAccessError::GraphqlSetStars(error)),
            };
            if taken {
                self.storage()
                    .await
                    .delete_pending_stars(&changes)
                    .await
                    .map_err(DataAccessError::StoreAlbum)?;
            }
        }
        Ok(())
    }
    /// "Abbrechen": drops all waiting changes of the album.
    pub async fn clear_pending_keywords(&self, album_id: &str) -> Result<(), DataAccessError> {
        let keys: Box<[Box<str>]> = self
            .pending_keywords(album_id)
            .await?
            .into_vec()
            .into_iter()
            .map(|p| p.key)
            .collect();
        self.change_pending_keywords(Box::default(), keys).await
    }
    /// "Speichern": sends the waiting changes of the album in one `mutate` and, if the server took them, stores the
    /// new tags in the local copy of `entries` (the entries of the album as the server last sent them) and drops
    /// the waiting changes. Returns the entries with new tags.
    pub async fn save_pending_keywords(
        &self,
        album_id: &str,
        entries: Box<[AlbumEntry]>,
    ) -> Result<Box<[AlbumEntry]>, DataAccessError> {
        let token = self.valid_token_str().await.ok_or(DataAccessError::NotSignedIn)?;
        let mut pending = self.pending_keywords(album_id).await?;
        if pending.is_empty() {
            return Ok(Box::default());
        }
        pending.sort_by(|a, b| a.key.cmp(&b.key));
        let updates = pending
            .iter()
            .map(|change| {
                // the graphql client wants `String`
                let album_id = change.album_id.to_string();
                let album_entry_id = change.entry_id.to_string();
                let keyword = change.keyword.to_string();
                if change.add {
                    mutate::MutationData {
                        add_keyword_mutation: Some(mutate::AddKeywordMutation {
                            album_id,
                            album_entry_id,
                            keyword,
                        }),
                        remove_keyword_mutation: None,
                    }
                } else {
                    mutate::MutationData {
                        add_keyword_mutation: None,
                        remove_keyword_mutation: Some(mutate::RemoveKeywordMutation {
                            album_id,
                            album_entry_id,
                            keyword,
                        }),
                    }
                }
            })
            .collect();
        let response = self
            .query_signed_in::<Mutate>(&token, mutate::Variables { updates })
            .await
            .map_err(DataAccessError::GraphqlMutate)?;
        if let Some(error) = response.mutate.errors.first() {
            return Err(DataAccessError::Refused(error.message.as_str().into()));
        }
        let modified = response.mutate.modified_entries;
        let changed: Box<[AlbumEntry]> = entries
            .into_vec()
            .into_iter()
            .filter_map(|mut entry| {
                let new = modified.iter().find(|m| m.id == *entry.entry_id)?;
                entry.keywords = new.keywords.iter().map(|k| k.clone().into_boxed_str()).collect();
                Some(entry)
            })
            .collect();
        self.storage()
            .await
            .store_album_entries(changed.clone())
            .await
            .map_err(DataAccessError::StoreAlbum)?;
        self.change_pending_keywords(Box::default(), pending.iter().map(|p| p.key.clone()).collect())
            .await?;
        Ok(changed)
    }
    pub fn fetch_album_content_interactive(
        self: Rc<Self>,
        id: &str,
    ) -> impl Stream<Item = DataFetchMessage<Box<[AlbumEntry]>>> {
        let (tx, rx) = mpsc::channel(10);
        let s_clone = self.clone();
        let id = id.to_string();

        spawn_local(async move {
            match s_clone.do_fetch_album_entries_interactive(tx.clone(), id).await {
                Err(DoFetchError::ExternalError(e)) => {
                    tx.send(DataFetchMessage::Error(e)).await.expect("Cannot send message");
                }
                Err(DoFetchError::StreamError(e)) => {
                    error!("Cannot send message: {e}");
                }
                Ok(()) => {}
            };
        });
        ReceiverStream::new(rx)
    }
    async fn do_fetch_album_entries_interactive(
        &self,
        tx: mpsc::Sender<DataFetchMessage<Box<[AlbumEntry]>>>,
        id: String,
    ) -> Result<(), DoFetchError<Box<[AlbumEntry]>>> {
        let result = self.storage().await.list_album_entries(&id).await;
        let stored_entries = result.map_err(DataAccessError::FetchAlbum)?.clone();
        tx.send(DataFetchMessage::Data(stored_entries.clone())).await?;
        if let Some(token) = self.valid_token_str().await {
            let mut existing_entries = IntoIterator::into_iter(stored_entries)
                .map(|e| (e.entry_id().to_string().into_boxed_str(), e))
                .collect::<HashMap<_, _>>();
            let responses = self
                .query_signed_in::<AlbumContent>(&token, album_content::Variables { album_id: id.clone() })
                .await
                .map_err(DataAccessError::GraphqlAlbumContent)?;
            let entries = responses
                .album_by_id
                .as_ref()
                .map(|a| a.entries.as_slice())
                .unwrap_or_default();
            let pending_stars: HashMap<Box<str>, bool> = self
                .storage()
                .await
                .list_pending_stars(Some(&id))
                .await
                .map_err(DataAccessError::FetchAlbum)?
                .into_vec()
                .into_iter()
                .map(|p| (p.entry_id, p.starred))
                .collect();
            let entry_count = entries.len();
            let mut found_entries = Vec::with_capacity(entry_count);
            let mut modified_entries = Vec::with_capacity(entry_count);
            let step_size = 1.max(entry_count / 100);
            for (idx, entry) in entries.iter().enumerate() {
                if idx % step_size == 0 {
                    tx.send(DataFetchMessage::Progress(idx as f64 / entry_count as f64))
                        .await?;
                }
                let entry_id = entry.id.clone().into_boxed_str();
                let existing_entry = existing_entries.remove(entry_id.as_ref());
                // a star that is not on the server yet counts as it was set here
                let starred = pending_stars.get(&entry_id).copied().unwrap_or(entry.starred);
                let entry = album_entry!(id.clone().into_boxed_str(), entry_id, entry, starred);
                if Some(&entry) != existing_entry.as_ref() {
                    modified_entries.push(entry.clone());
                }
                found_entries.push(entry);
            }
            tx.send(DataFetchMessage::Data(found_entries.into_boxed_slice()))
                .await?;

            if !modified_entries.is_empty() {
                self.storage()
                    .await
                    .store_album_entries(modified_entries)
                    .await
                    .map_err(DataAccessError::FetchAlbum)?;
            }
            if !existing_entries.is_empty() {
                self.storage()
                    .await
                    .remove_album_entries(existing_entries.values())
                    .await
                    .map_err(DataAccessError::FetchAlbum)?;
            }
        }
        Ok(())
    }
    // the wasm client has one thread: the `Arc`s are shared with the futures, not between threads
    #[allow(clippy::arc_with_non_send_sync)]
    pub async fn fetch_thumbnail(
        &self,
        entry: &AlbumEntry,
        max_length: Option<u16>,
    ) -> Result<Arc<Mutex<MediaUrl>>, FrontendError> {
        let entry_path = thumbnail_url(&entry.album_id, &entry.entry_id, max_length);
        let mut read_lock = self.thumbnails.lock().await;
        if let Some(url) = read_lock.get(entry_path.as_str()) {
            return Ok(url.clone());
        }
        drop(read_lock);

        // a cache that fails (Safari: private mode, quota, a busy storage) must not keep the picture away: then it is
        // fetched from the network
        let cached = match JsFuture::from(self.cache_storage.match_with_str(&entry_path)).await {
            Ok(result) if !result.is_undefined() => extract_blob_from_result(result).await.ok(),
            Ok(_) => None,
            Err(e) => {
                warn!("Cannot read the cache for {entry_path}: {e:?}");
                None
            }
        };
        if let Some(media_url) = cached {
            let arc = Arc::new(Mutex::new(media_url));
            let mut urls = self.thumbnails.lock().await;
            urls.put(entry_path.into_boxed_str(), arc.clone());
            return Ok(arc);
        }
        let Some(token) = self.valid_token_str().await else {
            return Err(FrontendError::NotLoggedIn);
        };
        // a few requests at a time: a grid asks for dozens of pictures at once, and Safari answers part of them with
        // "Load failed"
        let _slot = self.thumbnail_slots.acquire().await;
        let response = fetch_blob(&token, &entry_path).await?;
        // the copy goes to the cache, the picture comes from the answer itself
        if let Ok(copy) = response.clone() {
            if let Err(e) = JsFuture::from(self.cache_storage.put_with_str(&entry_path, &copy)).await {
                warn!("Cannot store {entry_path} in the cache: {e:?}");
            }
        }
        let media_url = extract_blob_from_result(response.into())
            .await
            .map_err(js_to_frontend_error)?;
        let arc = Arc::new(Mutex::new(media_url));
        let mut urls = self.thumbnails.lock().await;
        urls.put(entry_path.into_boxed_str(), arc.clone());
        Ok(arc)
    }
}
async fn extract_blob_from_result(result: JsValue) -> Result<MediaUrl, JsValue> {
    Ok(ObjectUrl::from(Blob::from(JsFuture::from(Response::from(result).blob()?).await?)).into())
}
fn js_to_frontend_error(error: JsValue) -> FrontendError {
    FrontendError::JS(error.into())
}
#[derive(Debug, Error)]
enum DoFetchError<D> {
    ExternalError(DataAccessError),
    StreamError(#[from] mpsc::error::SendError<DataFetchMessage<D>>),
}

impl<D, T: Into<DataAccessError>> From<T> for DoFetchError<D> {
    fn from(value: T) -> Self {
        DoFetchError::ExternalError(value.into())
    }
}

#[derive(Debug)]
pub enum DataFetchMessage<D> {
    Progress(f64),
    Data(D),
    Error(DataAccessError),
}

/// Why an address cannot carry the sign-in of the git service.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AddressProblem {
    #[error("{0}")]
    Invalid(url::ParseError),
    #[error("the address cannot carry a user")]
    NoUser,
    #[error("the address cannot carry a password")]
    NoPassword,
}

#[derive(Debug, Error, Clone)]
pub enum DataAccessError {
    #[error("Error initializing data access: {0}")]
    Initialization(StorageError),
    #[error("Error fetching album: {0}")]
    FetchAlbum(StorageError),
    #[error("Error Storing album: {0}")]
    StoreAlbum(StorageError),
    #[error("Error fetching albums: {0}")]
    GraphqlAllAlbumVersions(GraphqlAccessError<AllAlbumVersions>),
    #[error("Error fetch album details: {0}")]
    GraphqlGetAlbumDetails(GraphqlAccessError<GetAlbumDetails>),
    #[error("Error fetch album enries: {0}")]
    GraphqlAlbumContent(GraphqlAccessError<AlbumContent>),
    #[error("Error changing tags: {0}")]
    GraphqlMutate(GraphqlAccessError<Mutate>),
    #[error("Error sending the stars: {0}")]
    GraphqlSetStars(GraphqlAccessError<SetStars>),
    #[error("Error fetching the stars: {0}")]
    GraphqlStarredEntries(GraphqlAccessError<StarredEntries>),
    #[error("Not signed in")]
    NotSignedIn,
    /// a query failed; the text is the one of the graphql client
    #[error("Error from the server: {0}")]
    Query(Box<str>),
    #[error("Network error: {0}")]
    Network(Box<str>),
    /// a browser api failed; the text is the one of the browser
    #[error("Error in the browser: {0}")]
    Browser(Box<str>),
    #[error("Server refused the change: {0}")]
    Refused(Box<str>),
    #[error("Album {0} not found")]
    AlbumNotFound(Box<str>),
    #[error("Group {0} not found")]
    GroupNotFound(Box<str>),
    #[error("User {0} not found")]
    UserNotFound(Box<str>),
    #[error("The server created no password")]
    NoSyncPassword,
    #[error("The address of the page is unknown")]
    UnknownOrigin,
    #[error("The address of the git service is not usable: {0}")]
    Address(AddressProblem),
    #[error("Not enough space for {missing} photos")]
    NotEnoughSpace { missing: usize, needed: f64, free: f64 },
    #[error("{count} previews are missing, the last error: {last}")]
    PreviewsMissing { count: usize, last: Box<str> },
}

impl DataAccessError {
    pub fn lookup_error_message(&self) -> (Cow<'_, str>, Cow<'_, str>) {
        match self {
            DataAccessError::Initialization(error) => {
                ("Fehler bei der Initialisierung".into(), error.to_string().into())
            }
            DataAccessError::FetchAlbum(error) => {
                ("Fehler beim Laden der lokalen Daten".into(), error.to_string().into())
            }
            DataAccessError::GraphqlAllAlbumVersions(error) => (
                "Fehler beim Laden der Daten vom Server".into(),
                error.to_string().into(),
            ),
            DataAccessError::GraphqlGetAlbumDetails(error) => (
                "Fehler beim Laden der Daten vom Server".into(),
                error.to_string().into(),
            ),
            DataAccessError::GraphqlAlbumContent(error) => (
                "Fehler beim Laden der Daten vom Server".into(),
                error.to_string().into(),
            ),
            DataAccessError::GraphqlMutate(error) => {
                ("Fehler beim Ändern der Stichworte".into(), error.to_string().into())
            }
            DataAccessError::GraphqlSetStars(error) => {
                ("Fehler beim Senden der Sterne".into(), error.to_string().into())
            }
            DataAccessError::GraphqlStarredEntries(error) => {
                ("Fehler beim Laden der Sterne".into(), error.to_string().into())
            }
            DataAccessError::NotEnoughSpace { missing, needed, free } => (
                "Nicht genug Speicher".into(),
                format!(
                    "Nicht genug Speicher: für {missing} Fotos werden etwa {} gebraucht, frei sind {}",
                    crate::utils::storage::size(*needed),
                    crate::utils::storage::size(*free)
                )
                .into(),
            ),
            DataAccessError::PreviewsMissing { count, last } => (
                "Vorschaubilder fehlen".into(),
                format!("{count} Vorschaubilder fehlen: {last}").into(),
            ),
            DataAccessError::Query(message) => ("Fehler vom Server".into(), (&**message).into()),
            DataAccessError::Network(message) => ("Netzwerkfehler".into(), (&**message).into()),
            DataAccessError::Browser(message) => ("Fehler im Browser".into(), (&**message).into()),
            DataAccessError::AlbumNotFound(id) => {
                ("Nicht gefunden".into(), format!("Album {id} nicht gefunden").into())
            }
            DataAccessError::GroupNotFound(id) => {
                ("Nicht gefunden".into(), format!("Gruppe {id} nicht gefunden").into())
            }
            DataAccessError::UserNotFound(id) => {
                ("Nicht gefunden".into(), format!("Nutzer {id} nicht gefunden").into())
            }
            DataAccessError::NoSyncPassword => (
                "Fehler vom Server".into(),
                "Der Server hat kein Passwort erstellt (fehlende Berechtigung?)".into(),
            ),
            DataAccessError::UnknownOrigin => ("Fehler".into(), "Die Adresse der Seite ist unbekannt".into()),
            DataAccessError::Address(problem) => ("Fehler".into(), problem.to_string().into()),
            DataAccessError::NotSignedIn => ("Nicht angemeldet".into(), "Zum Ändern musst du angemeldet sein.".into()),
            DataAccessError::Refused(message) => ("Der Server hat die Änderung abgelehnt".into(), (&**message).into()),
            DataAccessError::StoreAlbum(error) => (
                "Fehler beim Speichern der lokalen Daten".into(),
                error.to_string().into(),
            ),
        }
    }
    pub fn render_error_message(&self) -> Html {
        let (title, content) = self.lookup_error_message();
        html! {
            <AlertGroup>
                <Alert inline=true title={title.to_string()} r#type={AlertType::Danger}>{AttrValue::from(content.into_owned())}</Alert>
            </AlertGroup>
        }
    }
}

impl From<GraphqlAccessError<AllAlbumVersions>> for DataAccessError {
    fn from(value: GraphqlAccessError<AllAlbumVersions>) -> Self {
        Self::GraphqlAllAlbumVersions(value)
    }
}
impl From<GraphqlAccessError<GetAlbumDetails>> for DataAccessError {
    fn from(value: GraphqlAccessError<GetAlbumDetails>) -> Self {
        Self::GraphqlGetAlbumDetails(value)
    }
}
