//! Import: photos of a directory of this device go to the server, are committed into their albums and can then be
//! deleted from the device. Needs the file system access api (Chromium).

use crate::utils::{
    fs, git_id,
    shared::{self, SharedError},
};
mod timeline;
mod upload;

use crate::{
    components::admin::{loading, notice, AdminPage},
    data::{
        server_api::graphql::model::{
            album_manage_update, import_commit, import_create_album, import_list_albums, import_poll_commit,
            overview_current_user, AlbumManageUpdate, ImportCommit, ImportCreateAlbum, ImportListAlbums,
            ImportPollCommit, OverviewCurrentUser,
        },
        storage::{StorageError, UploadedFile},
        DataAccess, DataAccessError,
    },
    pages::admin::album_manage::{from_input, INPUT_FORMAT},
};
use fs::FsError;
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonSize, ButtonVariant, Card, CardBody, CardTitle, Flex, FlexItem, Form, FormGroup,
    FormSelect, FormSelectOption, Progress, SpaceItems, Stack, Switch, TextInput, TextInputType,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    rc::Rc,
};
use timeline::{album_at, StartChange, Timeline, TimelineFile};
use tokio::sync::oneshot;
use upload::UploadError;
use web_sys::File;
use yew::{
    html, html::Scope, html_nested, platform::spawn_local, Callback, Component, Context, ContextHandle, Html,
    Properties,
};

/// Uploads that run at the same time.
const PARALLEL_UPLOADS: usize = 3;
/// The server deletes an upload after 24 hours (`cleanupOldUploads`); an upload that waits longer than this for its
/// commit is uploaded again.
const UPLOAD_KEPT_MS: f64 = 23.0 * 3600.0 * 1000.0;

#[derive(Clone, PartialEq)]
struct AlbumInfo {
    id: Box<str>,
    name: Box<str>,
    path: Box<[Box<str>]>,
    /// the autoadd times in milliseconds
    autoadd: Box<[f64]>,
}

/// A file of an upload that did not work and why.
#[derive(Debug)]
enum FailedUpload {
    SizeMismatch(Box<str>),
    Upload(Box<str>, UploadError),
}

impl std::fmt::Display for FailedUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FailedUpload::SizeMismatch(name) => write!(f, "{name} (Grösse stimmt nicht)"),
            FailedUpload::Upload(name, error) => write!(f, "{name} ({error})"),
        }
    }
}

/// What the page tells the user. The text is made when it is shown.
#[derive(Debug, thiserror::Error)]
enum Notice {
    #[error("{0}")]
    Fs(#[from] FsError),
    #[error("{0}")]
    Data(#[from] DataAccessError),
    #[error("{0}")]
    Shared(#[from] SharedError),
    #[error("Lesen der Uploads: {0}")]
    ReadUploads(StorageError),
    #[error("Speichern der Uploads: {0}")]
    StoreUploads(StorageError),
    #[error("Uploads zurücksetzen: {0}")]
    ResetUploads(StorageError),
    #[error("Keine neuen Dateien im Verzeichnis.")]
    NoNewFiles,
    #[error("{} Dateien konnten nicht hochgeladen werden: {}", .0.len(), join(.0))]
    UploadsFailed(Box<[FailedUpload]>),
    #[error("Der Server hat den Commit nicht angenommen (fehlende Berechtigung?)")]
    CommitNotAccepted,
    #[error("Ein Commit ist auf dem Server fehlgeschlagen. Die Dateien können nochmals committet werden.")]
    CommitFailedOnServer,
    #[error("Ohne Erlaubnis zum Ändern des Verzeichnisses kann nichts gelöscht werden.")]
    NoWritePermission,
    #[error("{file}: {error}")]
    DeleteFailed { file: Box<str>, error: FsError },
    #[error("{0}")]
    Kept(Kept),
    #[error("Album {0} erstellt")]
    AlbumCreated(Box<str>),
    #[error("Das Album konnte nicht erstellt werden (fehlende Berechtigung?)")]
    AlbumNotCreated,
    #[error("Die Auto-Add-Zeit konnte nicht gespeichert werden (fehlende Berechtigung?)")]
    AutoaddNotSaved,
    #[error("{0} Dateien lagen länger als einen Tag ungenutzt auf dem Server (er löscht sie dann) und werden beim nächsten Wählen des Verzeichnisses nochmals hochgeladen.")]
    UploadsExpired(usize),
}

/// Files that were not deleted because their copy in the album is not known to be the same.
#[derive(Debug, Default)]
struct Kept {
    /// the id of the file on the device is not the one the server read back
    differs: Vec<Box<str>>,
    /// the file on the device could not be read
    unreadable: Vec<(Box<str>, FsError)>,
    /// the server has no checked copy: committed by an older version, or the import did not take the file
    not_checked: Vec<Box<str>>,
}

impl Kept {
    fn is_empty(&self) -> bool {
        self.differs.is_empty() && self.unreadable.is_empty() && self.not_checked.is_empty()
    }
}

impl std::fmt::Display for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts = Vec::new();
        if !self.differs.is_empty() {
            parts.push(format!(
                "Weicht von der Kopie im Album ab, bitte nochmals importieren: {}",
                self.differs.join(", ")
            ));
        }
        if !self.unreadable.is_empty() {
            let files: Vec<String> = self
                .unreadable
                .iter()
                .map(|(file, e)| format!("{file} ({e})"))
                .collect();
            parts.push(format!("Konnte nicht gelesen werden: {}", files.join(", ")));
        }
        if !self.not_checked.is_empty() {
            parts.push(format!(
                "Keine geprüfte Kopie im Album (mit einer älteren Version committet oder vom Server nicht übernommen), bitte im Album nachsehen und von Hand löschen: {}",
                self.not_checked.join(", ")
            ));
        }
        write!(f, "Auf dem Gerät geblieben. {}", parts.join(". "))
    }
}

fn join(failed: &[FailedUpload]) -> String {
    failed.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

#[derive(Clone, PartialEq)]
struct JobInfo {
    phase: Phase,
    step: i64,
    total: i64,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Ready,
    AddFiles,
    WriteTree,
    Done,
    Failed,
    Unknown,
}

impl Phase {
    fn label(self) -> &'static str {
        match self {
            Phase::Ready => "Warte auf Server",
            Phase::AddFiles => "Dateien hinzufügen",
            Phase::WriteTree => "Abschliessen",
            Phase::Done => "Fertig",
            Phase::Failed => "Fehlgeschlagen",
            Phase::Unknown => "",
        }
    }
}

#[derive(Default)]
struct Model {
    albums: Rc<[AlbumInfo]>,
    files: Vec<UploadedFile>,
    loaded: bool,
    /// an editor may create albums (and gets access to the ones he creates)
    may_create_albums: bool,
    uploading: bool,
    busy: Option<&'static str>,
    /// 0 = no upload runs
    overall: f64,
    per_file: BTreeMap<Box<str>, f64>,
    /// files without a time of recording: the import does not take them, the server did not keep them
    without_time: Vec<Box<str>>,
    /// shared files that are not uploaded yet (the upload failed or no album fits)
    shared_waiting: usize,
    commit_after: HashSet<Box<str>>,
    /// the running commits per album
    jobs: BTreeMap<Box<str>, Vec<JobInfo>>,
    polling: bool,
    message: Option<Notice>,
}

/// The shared state of the page; the tasks change the model and ask for a new rendering.
#[derive(Clone)]
struct Ctx {
    access: Rc<DataAccess>,
    model: Rc<RefCell<Model>>,
    link: Scope<Import>,
}

impl Ctx {
    fn update(&self, change: impl FnOnce(&mut Model)) {
        change(&mut self.model.borrow_mut());
        self.redraw();
    }
    fn redraw(&self) {
        self.link.send_message(ImportMessage::Redraw);
    }
    fn say(&self, notice: impl Into<Notice>) {
        let notice = notice.into();
        self.update(|m| m.message = Some(notice));
    }
    async fn save(&self, files: &[UploadedFile]) {
        if let Err(e) = self.access.storage().await.store_uploaded_files(files).await {
            self.say(Notice::StoreUploads(e));
        }
    }
}

async fn load_all(ctx: Ctx) {
    match ctx
        .access
        .graphql::<ImportListAlbums>(import_list_albums::Variables {})
        .await
    {
        Ok(data) => {
            let albums = data
                .list_albums
                .into_iter()
                .map(|a| AlbumInfo {
                    name: a.name.unwrap_or_else(|| a.id.clone()).into(),
                    id: a.id.into(),
                    path: a.album_path.into_iter().map(Box::from).collect(),
                    autoadd: a
                        .autoadd_dates
                        .iter()
                        .map(|t| t.as_ref().timestamp_millis() as f64)
                        .collect(),
                })
                .collect();
            ctx.update(|m| m.albums = albums);
        }
        Err(e) => ctx.say(e),
    }
    if let Ok(data) = ctx
        .access
        .graphql::<OverviewCurrentUser>(overview_current_user::Variables {})
        .await
    {
        let editor = data.current_user.is_some_and(|u| u.can_edit.unwrap_or(false));
        ctx.update(|m| m.may_create_albums = editor);
    }
    match ctx.access.storage().await.list_uploaded_files().await {
        Ok(files) => ctx.update(|m| m.files = files),
        Err(e) => ctx.say(Notice::ReadUploads(e)),
    }
    forget_committed_shares(&ctx).await;
    forget_expired(&ctx).await;
    regroup(&ctx).await;
    ctx.update(|m| m.loaded = true);
    // files that another app shared: whoever shared them wants them uploaded
    upload_shared(ctx).await;
}

/// A file that is stored as uploaded: name, size and time of the source, to find it again in a directory.
async fn identity(file: &File) -> (Box<str>, f64, f64) {
    (file.name().into(), file.size(), file.last_modified())
}

async fn select_directory(ctx: Ctx) {
    let root = match fs::pick_directory().await {
        Ok(Some(root)) => root,
        Ok(None) => return,
        Err(e) => return ctx.say(e),
    };
    ctx.update(|m| {
        m.uploading = true;
        m.busy = Some("Analysiere …");
        m.without_time.clear();
        m.message = None;
    });
    let result = upload_directory(&ctx, &root).await;
    ctx.update(|m| {
        m.uploading = false;
        m.busy = None;
        m.overall = 0.0;
        m.per_file.clear();
    });
    match result {
        Ok(()) => {
            let albums: Box<[Box<str>]> = ctx.model.borrow().commit_after.iter().cloned().collect();
            for album in albums.into_vec() {
                commit(ctx.clone(), album).await;
            }
        }
        Err(e) => ctx.say(e),
    }
}

async fn upload_directory(ctx: &Ctx, root: &wasm_bindgen::JsValue) -> Result<(), FsError> {
    let found = fs::collect_files(root).await?;
    // what the stored uploads were: those are not sent again
    let stored = ctx.model.borrow().files.clone();
    let mut known = Vec::new();
    for entry in stored.iter().filter(|e| !e.source_directory.is_null()) {
        if fs::can_read(&entry.source_directory).await {
            if let Ok(file) = fs::get_file(&entry.source_file).await {
                known.push(identity(&file).await);
            }
        }
    }
    let mut pending = VecDeque::new();
    for item in found {
        let Ok(file) = fs::get_file(&item.file).await else {
            continue;
        };
        let id = identity(&file).await;
        if !known.contains(&id) {
            pending.push_back((item, file));
        }
    }
    if pending.is_empty() {
        ctx.say(Notice::NoNewFiles);
        return Ok(());
    }
    upload_pending(ctx, pending).await;
    Ok(())
}

/// Uploads the files, several at a time. Returns the names of those that the server kept (with or without album).
async fn upload_pending(ctx: &Ctx, pending: VecDeque<(fs::FoundFile, File)>) -> Vec<Box<str>> {
    let total: f64 = pending.iter().map(|(_, f)| f.size()).sum();
    let stored_names = Rc::new(RefCell::new(Vec::<Box<str>>::new()));
    ctx.update(|m| {
        m.busy = None;
        m.overall = 0.001;
    });

    let queue = Rc::new(RefCell::new(pending));
    let done_bytes = Rc::new(Cell::new(0.0_f64));
    let in_flight = Rc::new(RefCell::new(HashMap::<usize, f64>::new()));
    let failed = Rc::new(RefCell::new(Vec::<FailedUpload>::new()));
    let counter = Rc::new(Cell::new(0_usize));
    let mut waits = Vec::new();
    for _ in 0..PARALLEL_UPLOADS {
        let (tx, rx) = oneshot::channel::<()>();
        waits.push(rx);
        let (ctx, queue, done_bytes, in_flight, failed, counter, stored_names) = (
            ctx.clone(),
            queue.clone(),
            done_bytes.clone(),
            in_flight.clone(),
            failed.clone(),
            counter.clone(),
            stored_names.clone(),
        );
        spawn_local(async move {
            loop {
                let Some((item, file)) = queue.borrow_mut().pop_front() else {
                    break;
                };
                let key = counter.get();
                counter.set(key + 1);
                let size = file.size();
                let name = item.name.clone();
                ctx.update(|m| {
                    m.per_file.insert(name.clone(), 0.0);
                });
                let token = ctx.access.bearer_token().await.map(String::from).unwrap_or_default();
                let on_progress = {
                    let (ctx, in_flight, done_bytes, name) =
                        (ctx.clone(), in_flight.clone(), done_bytes.clone(), name.clone());
                    move |loaded: f64| {
                        in_flight.borrow_mut().insert(key, loaded);
                        let sent = done_bytes.get() + in_flight.borrow().values().sum::<f64>();
                        ctx.update(|m| {
                            m.per_file
                                .insert(name.clone(), if size > 0.0 { loaded / size } else { 1.0 });
                            m.overall = (sent / total.max(1.0)).clamp(0.001, 1.0);
                        });
                    }
                };
                let result = upload::upload(&token, &name, &file, on_progress).await;
                in_flight.borrow_mut().remove(&key);
                ctx.update(|m| {
                    m.per_file.remove(&name);
                });
                match result {
                    Ok(result) if (result.byte_count - size).abs() < 0.5 => {
                        done_bytes.set(done_bytes.get() + size);
                        // the album by the autoadd times known here (corrected on this page meanwhile; the server
                        // may still have its old index), the server's choice if none fits here
                        let album = result
                            .capture_time
                            .and_then(|time| album_at(&ctx.model.borrow().albums, time))
                            .or(result.suggested_album);
                        match (result.capture_time, album) {
                            // not kept by the server: the import does not take a file without a time of recording
                            (None, None) => ctx.update(|m| m.without_time.push(name)),
                            (capture_time, suggested_album) => {
                                let entry = UploadedFile {
                                    file_id: result.file_id,
                                    filename: name,
                                    size,
                                    committed: false,
                                    commit_enqueued: None,
                                    suggested_album,
                                    capture_time,
                                    uploaded_at: Some(js_sys::Date::now()),
                                    source_file: item.file,
                                    source_directory: item.directory,
                                    object_id: None,
                                };
                                ctx.save(std::slice::from_ref(&entry)).await;
                                stored_names.borrow_mut().push(entry.filename.clone());
                                ctx.update(|m| m.files.push(entry));
                            }
                        }
                    }
                    Ok(_) => failed.borrow_mut().push(FailedUpload::SizeMismatch(name)),
                    Err(e) => failed.borrow_mut().push(FailedUpload::Upload(name, e)),
                }
            }
            let _ = tx.send(());
        });
    }
    for rx in waits {
        let _ = rx.await;
    }
    let failed = failed.take();
    if !failed.is_empty() {
        ctx.say(Notice::UploadsFailed(failed.into()));
    }
    stored_names.take()
}

/// Uploads the files that were shared with the client, commits them and removes the uploaded ones from the cache of
/// the service worker. What fails or fits no album stays there and is offered again at the next visit.
async fn upload_shared(ctx: Ctx) {
    let shared = match shared::list().await {
        Ok(shared) => shared,
        Err(e) => return ctx.say(e),
    };
    if shared.is_empty() {
        return ctx.update(|m| m.shared_waiting = 0);
    }
    ctx.update(|m| {
        m.uploading = true;
        m.without_time.clear();
        m.message = None;
    });
    let mut keys = HashMap::new();
    let mut pending = VecDeque::new();
    for item in shared.into_vec() {
        keys.insert(item.name.clone(), item.key);
        let found = fs::FoundFile {
            file: wasm_bindgen::JsValue::NULL,
            directory: wasm_bindgen::JsValue::NULL,
            name: item.name,
        };
        pending.push_back((found, item.file));
    }
    let stored = upload_pending(&ctx, pending).await;
    let uploaded: Vec<Box<str>> = stored.iter().filter_map(|name| keys.get(name).cloned()).collect();
    if let Err(e) = shared::remove(&uploaded).await {
        ctx.say(e);
    }
    let waiting = keys.len().saturating_sub(uploaded.len());
    ctx.update(|m| {
        m.uploading = false;
        m.overall = 0.0;
        m.per_file.clear();
        m.shared_waiting = waiting;
    });
    // as with a directory: the albums are committed only after the user looked at them (button "Commit" of the album),
    // or when "Nach dem Upload committen" was ticked for an album during the upload
    let albums: Box<[Box<str>]> = ctx.model.borrow().commit_after.iter().cloned().collect();
    for album in albums.into_vec() {
        commit(ctx.clone(), album).await;
    }
}

/// A shared file that is committed is in its album and has no source on this device that could be deleted: it leaves
/// the list by itself (the original stays in the app that shared it).
async fn forget_committed_shares(ctx: &Ctx) {
    let done: Vec<Box<str>> = ctx
        .model
        .borrow()
        .files
        .iter()
        .filter(|f| f.committed && !from_directory(f))
        .map(|f| f.file_id.clone())
        .collect();
    if done.is_empty() {
        return;
    }
    if let Err(e) = ctx.access.storage().await.remove_uploaded_files(&done).await {
        return ctx.say(Notice::StoreUploads(e));
    }
    ctx.update(|m| m.files.retain(|f| !done.contains(&f.file_id)));
}

/// Uploads of a directory that waited longer than the server keeps them are forgotten: the next upload of the
/// directory sends them again. A shared file stays (its copy in the cache of the service worker is gone after the
/// upload); its commit fails and it has to be shared again.
async fn forget_expired(ctx: &Ctx) {
    let now = js_sys::Date::now();
    let expired: Vec<Box<str>> = ctx
        .model
        .borrow()
        .files
        .iter()
        .filter(|f| !f.committed && f.commit_enqueued.is_none() && from_directory(f))
        .filter(|f| f.uploaded_at.is_some_and(|t| now - t > UPLOAD_KEPT_MS))
        .map(|f| f.file_id.clone())
        .collect();
    if expired.is_empty() {
        return;
    }
    if let Err(e) = ctx.access.storage().await.remove_uploaded_files(&expired).await {
        return ctx.say(Notice::StoreUploads(e));
    }
    ctx.update(|m| {
        m.files.retain(|f| !expired.contains(&f.file_id));
        m.message = Some(Notice::UploadsExpired(expired.len()));
    });
}

/// Stored files of the commit of one album were shared, not picked from a directory: nothing to delete there.
fn from_directory(file: &UploadedFile) -> bool {
    !file.source_directory.is_null() && !file.source_directory.is_undefined()
}

async fn commit(ctx: Ctx, album: Box<str>) {
    let files: Vec<UploadedFile> = ctx
        .model
        .borrow()
        .files
        .iter()
        .filter(|f| f.suggested_album.as_deref() == Some(&*album) && !f.committed && f.commit_enqueued.is_none())
        .cloned()
        .collect();
    if files.is_empty() {
        return;
    }
    ctx.update(|m| m.busy = Some("Commit …"));
    let data = import_commit::CommitData {
        album_id: album.to_string(),
        files: files
            .iter()
            .map(|f| import_commit::ImportFile {
                file_id: f.file_id.to_string(),
                filename: Some(f.filename.to_string()),
                size: Some(f.size as i64),
            })
            .collect(),
    };
    match ctx
        .access
        .graphql::<ImportCommit>(import_commit::Variables { data })
        .await
    {
        Ok(response) => match response.enqueue_commit {
            Some(job) => {
                let accepted: HashSet<Box<str>> = job.files.into_iter().map(|f| f.file_id.into()).collect();
                let mut changed = Vec::new();
                ctx.update(|m| {
                    for file in m.files.iter_mut().filter(|f| accepted.contains(&f.file_id)) {
                        file.commit_enqueued = Some(job.commit_job_id.as_str().into());
                        changed.push(file.clone());
                    }
                });
                ctx.save(&changed).await;
            }
            None => ctx.say(Notice::CommitNotAccepted),
        },
        Err(e) => ctx.say(e),
    }
    ctx.update(|m| m.busy = None);
}

/// Asks the server about every running commit; finished files count as committed.
async fn poll(ctx: Ctx) {
    if ctx.model.borrow().polling {
        return;
    }
    let running: BTreeSet<(Box<str>, Box<str>)> = ctx
        .model
        .borrow()
        .files
        .iter()
        .filter(|f| !f.committed)
        .filter_map(|f| {
            f.commit_enqueued
                .clone()
                .map(|job| (f.suggested_album.clone().unwrap_or_default(), job))
        })
        .collect();
    if running.is_empty() {
        if !ctx.model.borrow().jobs.is_empty() {
            ctx.update(|m| m.jobs.clear());
        }
        return;
    }
    ctx.model.borrow_mut().polling = true;
    let mut jobs: BTreeMap<Box<str>, Vec<JobInfo>> = BTreeMap::new();
    for (album, job) in running {
        match ctx
            .access
            .graphql::<ImportPollCommit>(import_poll_commit::Variables { id: job.to_string() })
            .await
        {
            Ok(data) => {
                let Some(state) = data.poll_commit_state else { continue };
                let phase = match state.current_phase {
                    Some(import_poll_commit::CommitPhase::READY) => Phase::Ready,
                    Some(import_poll_commit::CommitPhase::ADD_FILES) => Phase::AddFiles,
                    Some(import_poll_commit::CommitPhase::WRITE_TREE) => Phase::WriteTree,
                    Some(import_poll_commit::CommitPhase::DONE) => Phase::Done,
                    Some(import_poll_commit::CommitPhase::FAILED) => Phase::Failed,
                    _ => Phase::Unknown,
                };
                let done: HashMap<Box<str>, Option<Box<str>>> = state
                    .files
                    .into_iter()
                    .map(|f| (f.file_id.into(), f.object_id.map(Box::from)))
                    .collect();
                let mut changed = Vec::new();
                ctx.update(|m| {
                    for file in m
                        .files
                        .iter_mut()
                        .filter(|f| f.commit_enqueued.as_deref() == Some(&*job))
                    {
                        match phase {
                            Phase::Done if done.contains_key(&file.file_id) => {
                                file.commit_enqueued = None;
                                file.committed = true;
                                file.object_id = done.get(&file.file_id).cloned().flatten();
                                changed.push(file.clone());
                            }
                            // the next commit may try these files again
                            Phase::Failed => {
                                file.commit_enqueued = None;
                                changed.push(file.clone());
                            }
                            _ => {}
                        }
                    }
                    if phase == Phase::Failed {
                        m.message = Some(Notice::CommitFailedOnServer);
                    }
                });
                ctx.save(&changed).await;
                forget_committed_shares(&ctx).await;
                jobs.entry(album).or_default().push(JobInfo {
                    phase,
                    step: state.current_step.unwrap_or(0),
                    total: state.total_step_count.unwrap_or(0),
                });
            }
            Err(e) => ctx.say(e),
        }
    }
    ctx.update(|m| {
        m.jobs = jobs;
        m.polling = false;
    });
}

/// Deletes the committed files of an album from the device.
async fn delete_committed(ctx: Ctx, album: Box<str>) {
    let files: Vec<UploadedFile> = ctx
        .model
        .borrow()
        .files
        .iter()
        .filter(|f| f.suggested_album.as_deref() == Some(&*album) && f.committed && from_directory(f))
        .cloned()
        .collect();
    ctx.update(|m| m.busy = Some("Prüfe und lösche …"));
    let mut removed = Vec::new();
    let mut kept = Kept::default();
    for file in &files {
        // the server read the file back from the album; the copy on the device must be the same, byte for byte
        let Some(stored) = file.object_id.as_deref() else {
            kept.not_checked.push(file.filename.clone());
            continue;
        };
        let local = match fs::get_file(&file.source_file).await {
            Ok(local) => git_id::of_file(&local).await,
            Err(e) => Err(e),
        };
        match local {
            Ok(id) if &*id == stored => {}
            Ok(_) => {
                kept.differs.push(file.filename.clone());
                continue;
            }
            Err(error) => {
                kept.unreadable.push((file.filename.clone(), error));
                continue;
            }
        }
        if !fs::request_write(&file.source_directory).await {
            ctx.say(Notice::NoWritePermission);
            break;
        }
        match fs::remove_entry(&file.source_directory, &file.filename).await {
            Ok(()) => removed.push(file.file_id.clone()),
            Err(error) => {
                ctx.say(Notice::DeleteFailed {
                    file: file.filename.clone(),
                    error,
                });
                break;
            }
        }
    }
    if !kept.is_empty() {
        ctx.say(Notice::Kept(kept));
    }
    if let Err(e) = ctx.access.storage().await.remove_uploaded_files(&removed).await {
        ctx.say(Notice::StoreUploads(e));
    }
    ctx.update(|m| {
        m.files.retain(|f| !removed.contains(&f.file_id));
        m.busy = None;
    });
}

/// Sorts the files that can still change their album (uploaded, not committed, with a time of recording) by the autoadd
/// times known here; the server's choice was made with its index of the moment of the upload.
async fn regroup(ctx: &Ctx) {
    let mut changed = Vec::new();
    ctx.update(|m| {
        // without the list of the albums every file would lose its album
        if m.albums.is_empty() {
            return;
        }
        let Model { albums, files, .. } = m;
        for file in files.iter_mut().filter(|f| !f.committed && f.commit_enqueued.is_none()) {
            let Some(time) = file.capture_time else { continue };
            let album = album_at(albums, time);
            if album != file.suggested_album {
                file.suggested_album = album;
                changed.push(file.clone());
            }
        }
    });
    if !changed.is_empty() {
        ctx.save(&changed).await;
    }
}

fn graphql_time(millis: f64) -> Option<crate::data::server_api::graphql::model::DateTime> {
    chrono::DateTime::from_timestamp_millis(millis as i64).map(Into::into)
}

/// Saves a start of an album from the time line on the server (for every later import as well) and sorts the files
/// again.
async fn change_start(ctx: Ctx, change: StartChange) {
    ctx.update(|m| {
        m.busy = Some("Speichere Auto-Add …");
        m.message = None;
    });
    let (album, autoadd): (Option<Box<str>>, Box<[f64]>) = match change {
        StartChange::Set { album, time } => (Some(album), Box::new([time])),
        StartChange::Remove { album } => (Some(album), Box::new([])),
        StartChange::Create { path, time } => {
            let result = ctx
                .access
                .graphql::<ImportCreateAlbum>(import_create_album::Variables {
                    path: path.iter().map(ToString::to_string).collect(),
                    autoadd: graphql_time(time).map(|t| vec![t]),
                })
                .await;
            match result {
                // the server answers with null (and no error) if the user may not create albums
                Ok(data) => match data.create_album {
                    Some(created) => {
                        let name = path.last().cloned().unwrap_or_default();
                        ctx.update(|m| {
                            let mut albums = m.albums.to_vec();
                            albums.push(AlbumInfo {
                                id: created.id.into(),
                                name: name.clone(),
                                path,
                                autoadd: Box::new([time]),
                            });
                            m.albums = albums.into();
                            m.message = Some(Notice::AlbumCreated(name));
                        });
                    }
                    None => ctx.say(Notice::AlbumNotCreated),
                },
                Err(e) => ctx.say(e),
            }
            (None, Box::new([]))
        }
    };
    if let Some(album) = album {
        let result = ctx
            .access
            .graphql::<AlbumManageUpdate>(album_manage_update::Variables {
                id: album.to_string(),
                update: album_manage_update::AlbumUpdate {
                    new_album_title: None,
                    new_title_entry: None,
                    new_labels: vec![],
                    remove_labels: vec![],
                    autoadd: Some(autoadd.iter().filter_map(|t| graphql_time(*t)).collect()),
                },
            })
            .await;
        match result {
            Ok(data) if data.update_album.is_some() => ctx.update(|m| {
                let mut albums = m.albums.to_vec();
                for info in albums.iter_mut().filter(|a| a.id == album) {
                    info.autoadd = autoadd.clone();
                }
                m.albums = albums.into();
            }),
            Ok(_) => ctx.say(Notice::AutoaddNotSaved),
            Err(e) => ctx.say(e),
        }
    }
    regroup(&ctx).await;
    ctx.update(|m| m.busy = None);
}

async fn reset(ctx: Ctx) {
    if let Err(e) = ctx.access.storage().await.remove_all_uploaded_files().await {
        ctx.say(Notice::ResetUploads(e));
        return;
    }
    ctx.update(|m| {
        m.files.clear();
        m.jobs.clear();
    });
}

#[derive(Default)]
struct AlbumStats {
    uploaded: usize,
    submitted: usize,
    committed: usize,
}

/// Per album (none: the files that wait for an autoadd time).
fn stats(files: &[UploadedFile]) -> BTreeMap<Option<Box<str>>, AlbumStats> {
    let mut result: BTreeMap<Option<Box<str>>, AlbumStats> = BTreeMap::new();
    for file in files {
        let entry = result.entry(file.suggested_album.clone()).or_default();
        if file.committed {
            entry.committed += 1;
        } else if file.commit_enqueued.is_some() {
            entry.submitted += 1;
        } else {
            entry.uploaded += 1;
        }
    }
    result
}

pub enum ImportMessage {
    /// the model was changed by a task: draw again
    Redraw,
}

pub struct Import {
    ctx: Option<Ctx>,
    _access: Option<ContextHandle<Rc<DataAccess>>>,
    model: Rc<RefCell<Model>>,
    /// asks the server about the running commits
    timer: Option<gloo::timers::callback::Interval>,
}

impl Component for Import {
    type Message = ImportMessage;
    type Properties = ();

    fn create(c: &Context<Self>) -> Self {
        let model = Rc::new(RefCell::new(Model::default()));
        let (access, handle) = match c.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        let ctx = access.map(|access| Ctx {
            access,
            model: model.clone(),
            link: c.link().clone(),
        });
        let mut timer = None;
        if let Some(ctx) = ctx.clone() {
            spawn_local(load_all(ctx.clone()));
            timer = Some(gloo::timers::callback::Interval::new(5000, move || {
                spawn_local(poll(ctx.clone()))
            }));
        }
        Self {
            ctx,
            _access: handle,
            model,
            timer,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        let ImportMessage::Redraw = msg;
        true
    }

    fn destroy(&mut self, _ctx: &Context<Self>) {
        self.timer = None;
    }

    fn view(&self, _c: &Context<Self>) -> Html {
        self.draw()
    }
}

impl Import {
    fn draw(&self) -> Html {
        let model = &self.model;
        let Some(ctx) = self.ctx.clone() else {
            return loading("Warte auf die Anmeldung …");
        };
        let m = model.borrow();
        if !m.loaded {
            return loading("Lade …");
        }
        let names: HashMap<&str, &str> = m.albums.iter().map(|a| (&*a.id, &*a.name)).collect();
        let busy = m.busy.is_some() || m.uploading;

        let select = {
            let ctx = ctx.clone();
            Callback::from(move |_| spawn_local(select_directory(ctx.clone())))
        };
        let reset_button = (!m.files.is_empty()).then(|| {
        let ctx = ctx.clone();
        let onclick = Callback::from(move |_| spawn_local(reset(ctx.clone())));
        html_nested! {<FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={busy} {onclick} label="Uploads zurücksetzen"/></FlexItem>}
    });
        let progress = (m.overall > 0.0).then(|| {
        html! {
            <Stack gutter=true>
                <Progress value={m.overall} description="Gesamt"/>
                {for m.per_file.iter().map(|(name, value)| html! {<Progress size={patternfly_yew::prelude::ProgressSize::Small} value={*value} description={name.to_string()}/>})}
            </Stack>
        }
    });
        let without_time = (!m.without_time.is_empty()).then(|| {
        html! {
            <Alert inline=true r#type={AlertType::Warning} title={format!("{} Dateien ohne Aufnahmezeit", m.without_time.len())}>
                <p>{"Der Import übernimmt nur Fotos und Videos mit einer Aufnahmezeit (JPEG, TIFF, MP4). Diese Dateien bleiben auf dem Gerät."}</p>
                <ul>{for m.without_time.iter().map(|n| html! {<li>{n.to_string()}</li>})}</ul>
            </Alert>
        }
    });
        let albums = stats(&m.files).into_iter().map(|(album, stat)| {
        let Some(album) = album else {
            // files that the server kept without an album: the time line places them
            return html! {
                <Card key="-">
                    <CardTitle>{"Ohne Album"}</CardTitle>
                    <CardBody>
                        {format!("{} Dateien warten: kein Album hat eine Auto-Add-Zeit davor. In der Zeitleiste ein Album beginnen lassen.", stat.uploaded)}
                    </CardBody>
                </Card>
            };
        };
        let name = names.get(&*album).map(|n| n.to_string()).unwrap_or_else(|| album.to_string());
        let commit_button = (stat.uploaded > 0).then(|| {
            let (ctx, album) = (ctx.clone(), album.clone());
            let onclick = Callback::from(move |_| spawn_local(commit(ctx.clone(), album.clone())));
            html_nested! {<FlexItem><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={busy} {onclick} label={format!("{} Commit", stat.uploaded)}/></FlexItem>}
        });
        let delete_button = (stat.committed > 0).then(|| {
            let (ctx, album) = (ctx.clone(), album.clone());
            let count = stat.committed;
            let onclick = Callback::from(move |_| {
                let confirmed = web_sys::window()
                    .and_then(|w| {
                        w.confirm_with_message(&format!("{count} Dateien aus dem Verzeichnis auf diesem Gerät löschen?")).ok()
                    })
                    .unwrap_or(false);
                if confirmed {
                    spawn_local(delete_committed(ctx.clone(), album.clone()));
                }
            });
            html_nested! {<FlexItem><Button variant={ButtonVariant::Danger} size={ButtonSize::Small} disabled={busy} {onclick} label={format!("{} löschen", stat.committed)}/></FlexItem>}
        });
        let after = m.uploading.then(|| {
            let (ctx, id) = (ctx.clone(), album.clone());
            let onchange = Callback::from(move |on: bool| {
                ctx.model.borrow_mut().commit_after.retain(|a| a != &id);
                if on {
                    ctx.model.borrow_mut().commit_after.insert(id.clone());
                }
                ctx.redraw();
            });
            html_nested! {<FlexItem><Switch checked={m.commit_after.contains(&album)} {onchange} label="Nach dem Upload committen"/></FlexItem>}
        });
        let jobs = m.jobs.get(&album).into_iter().flatten().map(|job| {
            let value = if job.total > 0 { job.step as f64 / job.total as f64 } else { 0.0 };
            html! {<Progress {value} description={format!("Commit: {}", job.phase.label())}/>}
        });
        html! {
            <Card key={album.to_string()}>
                <CardTitle>{name}</CardTitle>
                <CardBody>
                    <Stack gutter=true>
                        <div>{format!("Total {} Dateien", stat.uploaded + stat.submitted + stat.committed)}</div>
                        <Flex space_items={[SpaceItems::Small]}>{for commit_button}{for delete_button}{for after}</Flex>
                        {for jobs}
                    </Stack>
                </CardBody>
            </Card>
        }
    });
        let directory_button = fs::supported().then(|| {
            html_nested! {<FlexItem><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={busy} onclick={select} label="Verzeichnis wählen"/></FlexItem>}
        });
        let hint = (!fs::supported()).then(|| {
            html! {<div>{"Dieser Browser kann kein Verzeichnis wählen (Chrome oder Edge am Computer). Fotos und Videos lassen sich aus anderen Apps mit «Teilen» hierher senden, wenn der Client als App installiert ist."}</div>}
        });
        let shared_waiting = (m.shared_waiting > 0).then(|| {
            let ctx = ctx.clone();
            let onclick = Callback::from(move |_| spawn_local(upload_shared(ctx.clone())));
            html! {
                <Alert inline=true r#type={AlertType::Warning} title={format!("{} geteilte Dateien warten", m.shared_waiting)}>
                    <p>{"Der Upload ist fehlgeschlagen oder es gibt noch kein passendes Album (Auto-Add-Zeit). Die Dateien bleiben auf diesem Gerät, bis sie hochgeladen sind."}</p>
                    <Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={busy} {onclick} label="Nochmals versuchen"/>
                </Alert>
            }
        });
        let import_card = html! {
            <Card>
                <CardTitle>{"Daten importieren"}</CardTitle>
                <CardBody>
                    <Stack gutter=true>
                        <Flex space_items={[SpaceItems::Small]}>
                            {for directory_button}
                            {for reset_button}
                        </Flex>
                        {for hint}
                        {m.busy.map(|b| html! {<div>{b}</div>})}
                        {for progress}
                        {for shared_waiting}
                        {for without_time}
                        {for albums}
                    </Stack>
                </CardBody>
            </Card>
        };
        let mut movable: Vec<TimelineFile> = m
            .files
            .iter()
            .filter(|f| !f.committed && f.commit_enqueued.is_none())
            .filter_map(|f| {
                f.capture_time.map(|time| TimelineFile {
                    time,
                    name: f.filename.clone(),
                    album: f.suggested_album.clone(),
                    source: f.source_file.clone(),
                })
            })
            .collect();
        movable.sort_by(|a, b| a.time.total_cmp(&b.time));
        let on_created = {
            let ctx = ctx.clone();
            Callback::from(move |_| spawn_local(load_all(ctx.clone())))
        };
        let parents: Rc<[Box<str>]> = Rc::from({
            let mut parents: BTreeSet<Box<str>> = BTreeSet::from([Box::<str>::default()]);
            for album in m.albums.iter() {
                if !album.path.is_empty() {
                    parents.insert(album.path[..album.path.len() - 1].join("/").into());
                }
            }
            parents.into_iter().collect::<Vec<_>>()
        });
        let timeline = (!movable.is_empty()).then(|| {
            let ctx = ctx.clone();
            let on_change = Callback::from(move |change| spawn_local(change_start(ctx.clone(), change)));
            html! {
                <Card>
                    <CardTitle>{"Zeitleiste"}</CardTitle>
                    <CardBody>
                        <Timeline files={Rc::<[TimelineFile]>::from(movable)} albums={m.albums.clone()}
                            parents={parents.clone()} may_create_albums={m.may_create_albums} {busy} {on_change}/>
                    </CardBody>
                </Card>
            }
        });
        html! {
            <AdminPage>
                {m.message.as_ref().map(notice)}
                {import_card}
                {timeline}
                if m.may_create_albums {
                    <CreateAlbum {parents} {on_created}/>
                }
            </AdminPage>
        }
    }
}

#[derive(Properties, PartialEq)]
struct CreateAlbumProps {
    parents: Rc<[Box<str>]>,
    on_created: Callback<()>,
}

enum CreateAlbumMessage {
    Parent(String),
    Name(String),
    Time(String),
    Create,
    Done(Notice),
}

/// A new album below a directory, optionally with the time from which new photos go to it (auto-add).
struct CreateAlbum {
    access: Option<Rc<DataAccess>>,
    _access: Option<ContextHandle<Rc<DataAccess>>>,
    parent: String,
    name: String,
    time: String,
    message: Option<Notice>,
}

impl Component for CreateAlbum {
    type Message = CreateAlbumMessage;
    type Properties = CreateAlbumProps;

    fn create(ctx: &Context<Self>) -> Self {
        let (access, handle) = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        Self {
            access,
            _access: handle,
            parent: String::new(),
            name: String::new(),
            time: chrono::Local::now().format(INPUT_FORMAT).to_string(),
            message: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            CreateAlbumMessage::Parent(value) => self.parent = value,
            CreateAlbumMessage::Name(value) => self.name = value,
            CreateAlbumMessage::Time(value) => self.time = value,
            CreateAlbumMessage::Done(notice) => self.message = Some(notice),
            CreateAlbumMessage::Create => {
                let Some(access) = self.access.clone() else {
                    return false;
                };
                let path: Vec<String> = self
                    .parent
                    .split('/')
                    .chain(self.name.split('/'))
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect();
                if path.is_empty() {
                    return false;
                }
                let autoadd = from_input(&self.time).map(|t| vec![t.into()]);
                let on_created = ctx.props().on_created.clone();
                ctx.link().send_future(async move {
                    let result = match access
                        .graphql::<ImportCreateAlbum>(import_create_album::Variables { path, autoadd })
                        .await
                    {
                        // the server answers with null (and no error) if the user may not create albums
                        Ok(data) => match data.create_album {
                            Some(album) => {
                                on_created.emit(());
                                Notice::AlbumCreated(album.id.into())
                            }
                            None => Notice::AlbumNotCreated,
                        },
                        Err(e) => Notice::Data(e),
                    };
                    CreateAlbumMessage::Done(result)
                });
                return false;
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let link = ctx.link();
        let on_parent = link.callback(|value: Option<String>| CreateAlbumMessage::Parent(value.unwrap_or_default()));
        let on_name = link.callback(CreateAlbumMessage::Name);
        let on_time = link.callback(CreateAlbumMessage::Time);
        let create = link.callback(|_| CreateAlbumMessage::Create);
        html! {
            <Card>
                <CardTitle>{"Album erstellen"}</CardTitle>
                <CardBody>
                    <Form>
                        <FormGroup label="Verzeichnis">
                            <FormSelect<String> value={Some(self.parent.clone())} onchange={on_parent}>
                                {for ctx.props().parents.iter().map(|p| html_nested! {
                                    <FormSelectOption<String> value={p.to_string()}
                                        description={if p.is_empty() { "(oberste Ebene)".to_string() } else { p.to_string() }}/>
                                })}
                            </FormSelect<String>>
                        </FormGroup>
                        <FormGroup label="Name">
                            <TextInput placeholder="Name des Albums" value={self.name.clone()} onchange={on_name}/>
                        </FormGroup>
                        <FormGroup label="Auto-Add ab">
                            <TextInput r#type={TextInputType::DateTimeLocal} value={self.time.clone()} onchange={on_time}/>
                        </FormGroup>
                        {self.message.as_ref().map(notice)}
                        <div><Button variant={ButtonVariant::Primary} onclick={create} label="Album erstellen"/></div>
                    </Form>
                </CardBody>
            </Card>
        }
    }
}
