//! Import: photos of a directory of this device go to the server, are committed into their albums and can then be
//! deleted from the device. Needs the file system access api (Chromium).

mod fs;
mod upload;

use crate::{
    components::admin::{loading, notice, AdminPage},
    data::{
        server_api::graphql::model::{
            import_commit, import_create_album, import_list_albums, import_poll_commit, overview_current_user,
            ImportCommit, ImportCreateAlbum, ImportListAlbums, ImportPollCommit, OverviewCurrentUser,
        },
        storage::UploadedFile,
        DataAccess,
    },
    pages::admin::album_manage::{from_input, INPUT_FORMAT},
};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonSize, ButtonVariant, Card, CardBody, CardTitle, Flex, FlexItem, FormSelect,
    FormSelectOption, Progress, SpaceItems, Stack, Switch, TextInput, TextInputType,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    rc::Rc,
};
use tokio::sync::oneshot;
use web_sys::File;
use yew::{
    function_component, html, html_nested, platform::spawn_local, use_context, use_effect_with, use_force_update,
    use_mut_ref, use_state, Callback, Html, Properties, UseForceUpdateHandle,
};

/// Uploads that run at the same time.
const PARALLEL_UPLOADS: usize = 3;

#[derive(Clone, PartialEq)]
struct AlbumInfo {
    id: String,
    name: String,
    path: Vec<String>,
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
    albums: Vec<AlbumInfo>,
    files: Vec<UploadedFile>,
    loaded: bool,
    is_admin: bool,
    uploading: bool,
    busy: Option<String>,
    /// 0 = no upload runs
    overall: f64,
    per_file: BTreeMap<String, f64>,
    without_album: Vec<String>,
    commit_after: HashSet<String>,
    /// the running commits per album
    jobs: BTreeMap<String, Vec<JobInfo>>,
    polling: bool,
    message: Option<String>,
}

/// The shared state of the page; the tasks change the model and ask for a new rendering.
#[derive(Clone)]
struct Ctx {
    access: Rc<DataAccess>,
    model: Rc<RefCell<Model>>,
    redraw: UseForceUpdateHandle,
}

impl Ctx {
    fn update(&self, change: impl FnOnce(&mut Model)) {
        change(&mut self.model.borrow_mut());
        self.redraw.force_update();
    }
    fn say(&self, text: impl Into<String>) {
        let text = text.into();
        self.update(|m| m.message = Some(text));
    }
    async fn save(&self, files: &[UploadedFile]) {
        if let Err(e) = self.access.storage().await.store_uploaded_files(files).await {
            self.say(format!("Speichern der Uploads: {e}"));
        }
    }
}

async fn load_all(ctx: Ctx) {
    match ctx.access.graphql::<ImportListAlbums>(import_list_albums::Variables {}).await {
        Ok(data) => {
            let albums = data
                .list_albums
                .into_iter()
                .map(|a| AlbumInfo { name: a.name.unwrap_or_else(|| a.id.clone()), id: a.id, path: a.album_path })
                .collect();
            ctx.update(|m| m.albums = albums);
        }
        Err(e) => ctx.say(e.to_string()),
    }
    if let Ok(data) = ctx.access.graphql::<OverviewCurrentUser>(overview_current_user::Variables {}).await {
        let admin = data.current_user.is_some_and(|u| u.can_manage_users.unwrap_or(false));
        ctx.update(|m| m.is_admin = admin);
    }
    match ctx.access.storage().await.list_uploaded_files().await {
        Ok(files) => ctx.update(|m| m.files = files),
        Err(e) => ctx.say(format!("Lesen der Uploads: {e}")),
    }
    ctx.update(|m| m.loaded = true);
}

/// A file that is stored as uploaded: name, size and time of the source, to find it again in a directory.
async fn identity(file: &File) -> (String, f64, f64) {
    (file.name(), file.size(), file.last_modified())
}

async fn select_directory(ctx: Ctx) {
    let root = match fs::pick_directory().await {
        Ok(Some(root)) => root,
        Ok(None) => return,
        Err(e) => return ctx.say(e),
    };
    ctx.update(|m| {
        m.uploading = true;
        m.busy = Some("Analysiere …".into());
        m.without_album.clear();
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
            let albums: Vec<String> = ctx.model.borrow().commit_after.iter().cloned().collect();
            for album in albums {
                commit(ctx.clone(), album).await;
            }
        }
        Err(e) => ctx.say(e),
    }
}

async fn upload_directory(ctx: &Ctx, root: &wasm_bindgen::JsValue) -> Result<(), String> {
    let found = fs::collect_files(root).await?;
    // what the stored uploads were: those are not sent again
    let stored = ctx.model.borrow().files.clone();
    let mut known = Vec::new();
    for entry in &stored {
        if fs::can_read(&entry.source_directory).await {
            if let Ok(file) = fs::get_file(&entry.source_file).await {
                known.push(identity(&file).await);
            }
        }
    }
    let mut pending = VecDeque::new();
    for item in found {
        let Ok(file) = fs::get_file(&item.file).await else { continue };
        let id = identity(&file).await;
        if !known.contains(&id) {
            pending.push_back((item, file));
        }
    }
    let total: f64 = pending.iter().map(|(_, f)| f.size()).sum();
    if pending.is_empty() {
        ctx.say("Keine neuen Dateien im Verzeichnis.");
        return Ok(());
    }
    ctx.update(|m| {
        m.busy = None;
        m.overall = 0.001;
    });

    let queue = Rc::new(RefCell::new(pending));
    let done_bytes = Rc::new(Cell::new(0.0_f64));
    let in_flight = Rc::new(RefCell::new(HashMap::<usize, f64>::new()));
    let failed = Rc::new(RefCell::new(Vec::<String>::new()));
    let counter = Rc::new(Cell::new(0_usize));
    let mut waits = Vec::new();
    for _ in 0..PARALLEL_UPLOADS {
        let (tx, rx) = oneshot::channel::<()>();
        waits.push(rx);
        let (ctx, queue, done_bytes, in_flight, failed, counter) =
            (ctx.clone(), queue.clone(), done_bytes.clone(), in_flight.clone(), failed.clone(), counter.clone());
        spawn_local(async move {
            loop {
                let Some((item, file)) = queue.borrow_mut().pop_front() else { break };
                let key = counter.get();
                counter.set(key + 1);
                let size = file.size();
                let name = item.name.clone();
                ctx.update(|m| {
                    m.per_file.insert(name.clone(), 0.0);
                });
                let token = ctx.access.bearer_token().await.map(String::from).unwrap_or_default();
                let on_progress = {
                    let (ctx, in_flight, done_bytes, name) = (ctx.clone(), in_flight.clone(), done_bytes.clone(), name.clone());
                    move |loaded: f64| {
                        in_flight.borrow_mut().insert(key, loaded);
                        let sent = done_bytes.get() + in_flight.borrow().values().sum::<f64>();
                        ctx.update(|m| {
                            m.per_file.insert(name.clone(), if size > 0.0 { loaded / size } else { 1.0 });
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
                        match result.suggested_album {
                            // not stored: the next upload of this directory offers the file again, once an album
                            // with a matching autoadd time exists
                            None => ctx.update(|m| m.without_album.push(name)),
                            Some(album) => {
                                let entry = UploadedFile {
                                    file_id: result.file_id,
                                    filename: name,
                                    size,
                                    committed: false,
                                    commit_enqueued: None,
                                    suggested_album: album,
                                    source_file: item.file,
                                    source_directory: item.directory,
                                };
                                ctx.save(std::slice::from_ref(&entry)).await;
                                ctx.update(|m| m.files.push(entry));
                            }
                        }
                    }
                    Ok(_) => failed.borrow_mut().push(format!("{name} (Grösse stimmt nicht)")),
                    Err(e) => failed.borrow_mut().push(format!("{name} ({e})")),
                }
            }
            let _ = tx.send(());
        });
    }
    for rx in waits {
        let _ = rx.await;
    }
    let failed = failed.borrow();
    if !failed.is_empty() {
        ctx.say(format!("{} Dateien konnten nicht hochgeladen werden: {}", failed.len(), failed.join(", ")));
    }
    Ok(())
}

async fn commit(ctx: Ctx, album: String) {
    let files: Vec<UploadedFile> = ctx
        .model
        .borrow()
        .files
        .iter()
        .filter(|f| f.suggested_album == album && !f.committed && f.commit_enqueued.is_none())
        .cloned()
        .collect();
    if files.is_empty() {
        return;
    }
    ctx.update(|m| m.busy = Some("Commit …".into()));
    let data = import_commit::CommitData {
        album_id: album,
        files: files
            .iter()
            .map(|f| import_commit::ImportFile {
                file_id: f.file_id.clone(),
                filename: Some(f.filename.clone()),
                size: Some(f.size as i64),
            })
            .collect(),
    };
    match ctx.access.graphql::<ImportCommit>(import_commit::Variables { data }).await {
        Ok(response) => match response.enqueue_commit {
            Some(job) => {
                let accepted: HashSet<String> = job.files.into_iter().map(|f| f.file_id).collect();
                let mut changed = Vec::new();
                ctx.update(|m| {
                    for file in m.files.iter_mut().filter(|f| accepted.contains(&f.file_id)) {
                        file.commit_enqueued = Some(job.commit_job_id.clone());
                        changed.push(file.clone());
                    }
                });
                ctx.save(&changed).await;
            }
            None => ctx.say("Der Server hat den Commit nicht angenommen (fehlende Berechtigung?)"),
        },
        Err(e) => ctx.say(e.to_string()),
    }
    ctx.update(|m| m.busy = None);
}

/// Asks the server about every running commit; finished files count as committed.
async fn poll(ctx: Ctx) {
    if ctx.model.borrow().polling {
        return;
    }
    let running: BTreeSet<(String, String)> = ctx
        .model
        .borrow()
        .files
        .iter()
        .filter(|f| !f.committed)
        .filter_map(|f| f.commit_enqueued.clone().map(|job| (f.suggested_album.clone(), job)))
        .collect();
    if running.is_empty() {
        if !ctx.model.borrow().jobs.is_empty() {
            ctx.update(|m| m.jobs.clear());
        }
        return;
    }
    ctx.model.borrow_mut().polling = true;
    let mut jobs: BTreeMap<String, Vec<JobInfo>> = BTreeMap::new();
    for (album, job) in running {
        match ctx.access.graphql::<ImportPollCommit>(import_poll_commit::Variables { id: job.clone() }).await {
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
                let done: HashSet<String> = state.files.into_iter().map(|f| f.file_id).collect();
                let mut changed = Vec::new();
                ctx.update(|m| {
                    for file in m.files.iter_mut().filter(|f| f.commit_enqueued.as_deref() == Some(job.as_str())) {
                        match phase {
                            Phase::Done if done.contains(&file.file_id) => {
                                file.commit_enqueued = None;
                                file.committed = true;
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
                        m.message = Some("Ein Commit ist auf dem Server fehlgeschlagen. Die Dateien können nochmals committet werden.".into());
                    }
                });
                ctx.save(&changed).await;
                jobs.entry(album).or_default().push(JobInfo {
                    phase,
                    step: state.current_step.unwrap_or(0),
                    total: state.total_step_count.unwrap_or(0),
                });
            }
            Err(e) => ctx.say(e.to_string()),
        }
    }
    ctx.update(|m| {
        m.jobs = jobs;
        m.polling = false;
    });
}

/// Deletes the committed files of an album from the device.
async fn delete_committed(ctx: Ctx, album: String) {
    let files: Vec<UploadedFile> =
        ctx.model.borrow().files.iter().filter(|f| f.suggested_album == album && f.committed).cloned().collect();
    ctx.update(|m| m.busy = Some("Lösche …".into()));
    let mut removed = Vec::new();
    for file in &files {
        if !fs::request_write(&file.source_directory).await {
            ctx.say("Ohne Erlaubnis zum Ändern des Verzeichnisses kann nichts gelöscht werden.");
            break;
        }
        match fs::remove_entry(&file.source_directory, &file.filename).await {
            Ok(()) => removed.push(file.file_id.clone()),
            Err(e) => {
                ctx.say(format!("{}: {e}", file.filename));
                break;
            }
        }
    }
    if let Err(e) = ctx.access.storage().await.remove_uploaded_files(&removed).await {
        ctx.say(format!("Speichern der Uploads: {e}"));
    }
    ctx.update(|m| {
        m.files.retain(|f| !removed.contains(&f.file_id));
        m.busy = None;
    });
}

async fn reset(ctx: Ctx) {
    if let Err(e) = ctx.access.storage().await.remove_all_uploaded_files().await {
        ctx.say(e.to_string());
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

fn stats(files: &[UploadedFile]) -> BTreeMap<String, AlbumStats> {
    let mut result: BTreeMap<String, AlbumStats> = BTreeMap::new();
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

#[function_component]
pub fn Import() -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let model = use_mut_ref(Model::default);
    let redraw = use_force_update();
    let ctx = access.map(|access| Ctx { access, model: model.clone(), redraw });
    {
        let ctx = ctx.clone();
        use_effect_with(ctx.is_some(), move |_| {
            let mut timer = None;
            if let Some(ctx) = ctx {
                spawn_local(load_all(ctx.clone()));
                timer = Some(gloo::timers::callback::Interval::new(5000, move || spawn_local(poll(ctx.clone()))));
            }
            move || drop(timer)
        });
    }
    let Some(ctx) = ctx else {
        return loading("Warte auf die Anmeldung …");
    };
    let m = model.borrow();
    if !m.loaded {
        return loading("Lade …");
    }
    let names: HashMap<&str, &str> = m.albums.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();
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
                {for m.per_file.iter().map(|(name, value)| html! {<Progress size={patternfly_yew::prelude::ProgressSize::Small} value={*value} description={name.clone()}/>})}
            </Stack>
        }
    });
    let without_album = (!m.without_album.is_empty()).then(|| {
        html! {
            <Alert inline=true r#type={AlertType::Warning} title={format!("{} Dateien ohne Album", m.without_album.len())}>
                <p>{"Kein Album hat eine passende Auto-Add-Zeit. Album anlegen oder Auto-Add setzen und das Verzeichnis nochmals wählen."}</p>
                <ul>{for m.without_album.iter().map(|n| html! {<li>{n.clone()}</li>})}</ul>
            </Alert>
        }
    });
    let albums = stats(&m.files).into_iter().map(|(album, stat)| {
        let name = names.get(album.as_str()).map(|n| n.to_string()).unwrap_or_else(|| album.clone());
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
                ctx.redraw.force_update();
            });
            html_nested! {<FlexItem><Switch checked={m.commit_after.contains(&album)} {onchange} label="Nach dem Upload committen"/></FlexItem>}
        });
        let jobs = m.jobs.get(&album).into_iter().flatten().map(|job| {
            let value = if job.total > 0 { job.step as f64 / job.total as f64 } else { 0.0 };
            html! {<Progress {value} description={format!("Commit: {}", job.phase.label())}/>}
        });
        html! {
            <Card key={album.clone()}>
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
    let import_card = if fs::supported() {
        html! {
            <Card>
                <CardTitle>{"Daten importieren"}</CardTitle>
                <CardBody>
                    <Stack gutter=true>
                        <Flex space_items={[SpaceItems::Small]}>
                            <FlexItem><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={busy} onclick={select} label="Verzeichnis wählen"/></FlexItem>
                            {for reset_button}
                        </Flex>
                        {m.busy.clone().map(|b| html! {<div>{b}</div>})}
                        {for progress}
                        {for without_album}
                        {for albums}
                    </Stack>
                </CardBody>
            </Card>
        }
    } else {
        html! {<Alert inline=true r#type={AlertType::Warning} title="Der Import braucht einen Browser mit Zugriff auf Verzeichnisse (Chrome, Edge)."/>}
    };
    let on_created = {
        let ctx = ctx.clone();
        Callback::from(move |_| spawn_local(load_all(ctx.clone())))
    };
    let parents: Rc<Vec<String>> = Rc::new({
        let mut parents: BTreeSet<String> = BTreeSet::from([String::new()]);
        for album in &m.albums {
            if !album.path.is_empty() {
                parents.insert(album.path[..album.path.len() - 1].join("/"));
            }
        }
        parents.into_iter().collect()
    });
    html! {
        <AdminPage>
            {m.message.clone().map(notice)}
            {import_card}
            if m.is_admin {
                <CreateAlbum {parents} {on_created}/>
            }
        </AdminPage>
    }
}

#[derive(Properties, PartialEq)]
struct CreateAlbumProps {
    parents: Rc<Vec<String>>,
    on_created: Callback<()>,
}

/// A new album below a directory, optionally with the time from which new photos go to it (auto-add).
#[function_component]
fn CreateAlbum(props: &CreateAlbumProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let parent = use_state(String::new);
    let name = use_state(String::new);
    let time = use_state(|| chrono::Local::now().format(INPUT_FORMAT).to_string());
    let message = use_state(|| None::<String>);
    let create = {
        let (parent, name, time, message, on_created) =
            (parent.clone(), name.clone(), time.clone(), message.clone(), props.on_created.clone());
        Callback::from(move |_| {
            let Some(access) = access.clone() else { return };
            let path: Vec<String> = parent
                .split('/')
                .chain(name.split('/'))
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            if path.is_empty() {
                return;
            }
            let autoadd = from_input(&time).map(|t| vec![t.into()]);
            let (message, on_created) = (message.clone(), on_created.clone());
            spawn_local(async move {
                let text = match access
                    .graphql::<ImportCreateAlbum>(import_create_album::Variables { path, autoadd })
                    .await
                {
                    // the server answers with null (and no error) if the user may not create albums
                    Ok(data) => match data.create_album {
                        Some(album) => {
                            on_created.emit(());
                            format!("Album {} erstellt", album.id)
                        }
                        None => "Das Album konnte nicht erstellt werden (fehlende Berechtigung?)".to_string(),
                    },
                    Err(e) => e.to_string(),
                };
                message.set(Some(text));
            });
        })
    };
    let on_parent = {
        let parent = parent.clone();
        Callback::from(move |value: Option<String>| parent.set(value.unwrap_or_default()))
    };
    let on_name = {
        let name = name.clone();
        Callback::from(move |value: String| name.set(value))
    };
    let on_time = {
        let time = time.clone();
        Callback::from(move |value: String| time.set(value))
    };
    html! {
        <Card>
            <CardTitle>{"Album erstellen"}</CardTitle>
            <CardBody>
                <Stack gutter=true>
                    <Flex space_items={[SpaceItems::Medium]}>
                        <FlexItem>
                            <label for="new-album-parent">{"Verzeichnis "}</label>
                            <FormSelect<String> id="new-album-parent" value={Some((*parent).clone())} onchange={on_parent}>
                                {for props.parents.iter().map(|p| html_nested! {
                                    <FormSelectOption<String> value={p.clone()}
                                        description={if p.is_empty() { "(oberste Ebene)".to_string() } else { p.clone() }}/>
                                })}
                            </FormSelect<String>>
                        </FlexItem>
                        <FlexItem><TextInput placeholder="Name" value={(*name).clone()} onchange={on_name}/></FlexItem>
                        <FlexItem>
                            <label>{"Auto-Add ab "}
                                <TextInput r#type={TextInputType::DateTimeLocal} value={(*time).clone()} onchange={on_time}/>
                            </label>
                        </FlexItem>
                    </Flex>
                    {(*message).clone().map(notice)}
                    <div><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} onclick={create} label="Album erstellen"/></div>
                </Stack>
            </CardBody>
        </Card>
    }
}
