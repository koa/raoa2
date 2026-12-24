//! The instances that this one is paired with: pair with a code, see whether they answer, disconnect.
//!
//! The pairing itself is done by the server (`createPairingCode`, `acceptPairingCode`). The address that the other
//! instance reaches this one at is the address of this page.

use crate::{
    components::admin::{loading, notice, AdminContext, AdminPage},
    data::{
        server_api::graphql::model::{
            admin_accept_pairing_code, admin_create_pairing_code, admin_list_peers,
            admin_list_peers::SyncProblem as ListSyncProblem, admin_peer_status, admin_remove_peer,
            AdminAcceptPairingCode, AdminCreatePairingCode, AdminListPeers, AdminPeerStatus, AdminRemovePeer,
        },
        DataAccess, DataAccessError,
    },
    pages::admin::peer_sync::{PeerSyncSection, SyncConflict, SyncFailure, SyncInfo, SyncNotice, SyncProblem, SyncRun},
    utils::locale::date_time,
};
use patternfly_yew::prelude::{
    Button, ButtonSize, ButtonType, ButtonVariant, Card, CardBody, CardTitle, Clipboard, ClipboardVariant, Flex,
    FlexItem, FlexModifier, Form, FormGroup, List, ListItem, ListType, SpaceItems, Stack, TextInput,
};
use std::{
    collections::HashMap,
    fmt::{self, Display},
};
use yew::{html, html_nested, Component, Context, Html, MouseEvent, SubmitEvent};

/// Why a pairing or a call to the other instance failed, as the server tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// this instance has no key for the pairings
    NotConfigured,
    /// the text is no pairing code
    InvalidCode,
    /// the other instance refuses
    Rejected,
    /// the other instance does not answer
    Unreachable,
    Unknown,
}

impl Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Problem::NotConfigured => {
                "Auf dieser Instanz fehlt der Schlüssel für Gegenstellen (raoa.peer.secret, im Helm-Chart security.peerSecret)"
            }
            Problem::InvalidCode => "Das ist kein gültiger Code",
            Problem::Rejected => "Die andere Instanz lehnt ab: Der Code ist falsch, schon benutzt oder abgelaufen",
            Problem::Unreachable => "Die andere Instanz antwortet nicht",
            Problem::Unknown => "Unbekannter Fehler",
        })
    }
}

impl Problem {
    /// What a failing status check of a pairing that exists means.
    fn of_status(self) -> &'static str {
        match self {
            Problem::Rejected => "Die andere Instanz lehnt den Zugang ab (dort getrennt?)",
            Problem::Unreachable => "Antwortet nicht",
            Problem::NotConfigured => "Der Schlüssel dieser Instanz passt nicht mehr, neu verbinden",
            Problem::InvalidCode | Problem::Unknown => "Unbekannter Fehler",
        }
    }
}

// the generated code has an own enum for every query
macro_rules! problem_from {
    ($($module:ident :: $name:ident),*) => {$(
        impl From<$module::$name> for Problem {
            fn from(error: $module::$name) -> Self {
                use $module::$name::*;
                match error {
                    NOT_CONFIGURED => Problem::NotConfigured,
                    INVALID_CODE => Problem::InvalidCode,
                    REJECTED => Problem::Rejected,
                    UNREACHABLE => Problem::Unreachable,
                    Other(_) => Problem::Unknown,
                }
            }
        }
    )*};
}
problem_from!(
    admin_create_pairing_code::PairingError,
    admin_accept_pairing_code::PairingError,
    admin_peer_status::PairingError
);

/// What the page tells after an action.
#[derive(Clone, Debug)]
pub enum PeerNotice {
    Paired(Box<str>),
    PairingFailed(Problem),
    CodeFailed(Problem),
    Removed(Box<str>),
    NotRemoved,
    Failed(DataAccessError),
    Sync(SyncNotice),
}

impl Display for PeerNotice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PeerNotice::Paired(name) => write!(f, "Verbunden mit {name}"),
            PeerNotice::PairingFailed(problem) => write!(f, "Nicht verbunden: {problem}"),
            PeerNotice::CodeFailed(problem) => write!(f, "Kein Code erstellt: {problem}"),
            PeerNotice::Removed(name) => write!(f, "Verbindung zu {name} getrennt"),
            PeerNotice::NotRemoved => f.write_str("Die Verbindung konnte nicht getrennt werden"),
            PeerNotice::Failed(error) => write!(f, "{error}"),
            PeerNotice::Sync(notice) => write!(f, "{notice}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeerInfo {
    id: Box<str>,
    name: Box<str>,
    base_url: Box<str>,
    /// since when (milliseconds)
    created_at: Option<i64>,
    sync: SyncInfo,
}

/// What the other instance says to the status check.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Reachable { albums: Option<i64> },
    Problem(Problem),
}

/// A code that was made, to hand in on the other instance.
#[derive(Clone, Debug, PartialEq)]
pub struct IssuedCode {
    code: Box<str>,
    /// until when (milliseconds)
    valid_until: Option<i64>,
}

/// The address of this instance as the other one reaches it.
fn own_address() -> Result<String, DataAccessError> {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .ok_or(DataAccessError::UnknownOrigin)
}

async fn load_peers(access: &DataAccess) -> Result<Vec<PeerInfo>, DataAccessError> {
    let mut peers: Vec<PeerInfo> = access
        .graphql::<AdminListPeers>(admin_list_peers::Variables {})
        .await?
        .peers
        .into_iter()
        .map(|p| PeerInfo {
            id: p.id.into(),
            name: p.name.into(),
            base_url: p.base_url.into(),
            created_at: p.created_at.map(|t| t.as_ref().timestamp_millis()),
            sync: SyncInfo {
                enabled: p.sync.enabled,
                new_album_limit: p.sync.new_album_limit,
                new_albums_since: p.sync.new_albums_since.map(|t| *t.as_ref()),
                parallel_transfers: p.sync.parallel_transfers,
                last_run: p.sync.last_run.map(|t| t.as_ref().timestamp_millis()),
                last_success: p.sync.last_success.map(|t| t.as_ref().timestamp_millis()),
                problem: p.sync.problem.map(|problem| match problem {
                    ListSyncProblem::UNREACHABLE => SyncProblem::Unreachable,
                    ListSyncProblem::REJECTED => SyncProblem::Rejected,
                    ListSyncProblem::NOT_CONFIGURED => SyncProblem::NotConfigured,
                    ListSyncProblem::ERROR | ListSyncProblem::Other(_) => SyncProblem::Error,
                }),
                in_sync: p.sync.in_sync,
                updated: p.sync.updated,
                ahead: p.sync.ahead,
                not_selected: p.sync.not_selected,
                repacking: p.sync.repacking,
                conflicts: p
                    .sync
                    .conflicts
                    .into_iter()
                    .map(|c| SyncConflict {
                        album_id: c.album_id.into(),
                        path: c.path.into(),
                        local_head: c.local_head.map(Into::into),
                        remote_head: c.remote_head.map(Into::into),
                    })
                    .collect(),
                failures: p
                    .sync
                    .failures
                    .into_iter()
                    .map(|f| SyncFailure {
                        path: f.path.into(),
                        message: f.message.map(Into::into),
                    })
                    .collect(),
                running: p.sync.running.map(|r| SyncRun {
                    since: r.since.as_ref().timestamp_millis(),
                    last_seen: r.last_seen.as_ref().timestamp_millis(),
                    alive: r.alive,
                    done: r.done,
                    total: r.total,
                }),
            },
        })
        .collect();
    peers.sort_by_key(|p| p.name.to_lowercase());
    Ok(peers)
}

/// Asks every pairing for its status: the server calls the other instances, which can take a while.
async fn load_status(access: &DataAccess) -> Result<HashMap<Box<str>, Status>, DataAccessError> {
    Ok(access
        .graphql::<AdminPeerStatus>(admin_peer_status::Variables {})
        .await?
        .peers
        .into_iter()
        .map(|p| {
            let status = if p.status.reachable {
                Status::Reachable {
                    albums: p.status.albums,
                }
            } else {
                Status::Problem(p.status.problem.map(Problem::from).unwrap_or(Problem::Unknown))
            };
            (p.id.into(), status)
        })
        .collect())
}

async fn issue_code(access: &DataAccess) -> Result<Result<IssuedCode, Problem>, DataAccessError> {
    let answer = access
        .graphql::<AdminCreatePairingCode>(admin_create_pairing_code::Variables {
            base_url: own_address()?,
        })
        .await?
        .create_pairing_code;
    Ok(match (answer.code, answer.error) {
        (Some(code), _) => Ok(IssuedCode {
            code: code.into(),
            valid_until: answer.valid_until.map(|t| t.as_ref().timestamp_millis()),
        }),
        (None, error) => Err(error.map(Problem::from).unwrap_or(Problem::Unknown)),
    })
}

async fn accept_code(access: &DataAccess, code: String) -> Result<Result<Box<str>, Problem>, DataAccessError> {
    let answer = access
        .graphql::<AdminAcceptPairingCode>(admin_accept_pairing_code::Variables {
            code,
            base_url: own_address()?,
        })
        .await?
        .accept_pairing_code;
    Ok(match (answer.peer, answer.error) {
        (Some(peer), _) => Ok(peer.name.into()),
        (None, error) => Err(error.map(Problem::from).unwrap_or(Problem::Unknown)),
    })
}

/// The paired instances with the forms to pair a new one.
pub struct PeerList {
    context: AdminContext,
    /// number of the last load; an answer of an older load is dropped
    generation: u32,
    /// the same for the status of the other instances (a refresh of the list keeps it)
    status_generation: u32,
    peers: Option<Result<Vec<PeerInfo>, DataAccessError>>,
    /// per id of a pairing; missing while the question is on its way
    status: Option<Result<HashMap<Box<str>, Status>, DataAccessError>>,
    issued: Option<IssuedCode>,
    code_input: String,
    /// an action is running
    busy: bool,
    message: Option<PeerNotice>,
    /// a run that was asked for: the page loads the list again until the pairing shows a new run
    waiting: Option<Waiting>,
    timer: Option<gloo::timers::callback::Timeout>,
}

/// The run of a pairing that "Jetzt synchronisieren" asked for.
struct Waiting {
    id: Box<str>,
    name: Box<str>,
    /// the last run before the request (milliseconds)
    last_run: Option<i64>,
    tries: u32,
}

/// Looks this often for the result of a run that was asked for ...
const WAIT_TRIES: u32 = 15;
/// ... every so many milliseconds (the coordinator picks the request up within 10 s and the run takes its time).
const WAIT_STEP_MS: u32 = 4000;
/// While a run is going on, the list is read again this often (its progress, and the result at its end).
const RUNNING_STEP_MS: u32 = 10_000;

pub enum PeerListMessage {
    /// the number of the load, whether the status of the other instances is to be asked too, the list
    Loaded(u32, bool, Result<Vec<PeerInfo>, DataAccessError>),
    StatusLoaded(u32, Result<HashMap<Box<str>, Status>, DataAccessError>),
    Issue,
    Issued(Result<Result<IssuedCode, Problem>, DataAccessError>),
    CodeInput(String),
    Accept,
    Accepted(Result<Result<Box<str>, Problem>, DataAccessError>),
    Remove(Box<str>, Box<str>),
    Removed(Box<str>, Result<bool, DataAccessError>),
    SyncDone(SyncNotice),
    /// look for the result of the run that was asked for
    Poll,
}

impl PeerList {
    fn last_run_of(&self, id: &str) -> Option<i64> {
        match &self.peers {
            Some(Ok(peers)) => peers
                .iter()
                .find(|peer| &*peer.id == id)
                .and_then(|peer| peer.sync.last_run),
            _ => None,
        }
    }

    /// Some pairing has a run going on (one that still gives signs of life).
    fn any_running(&self) -> bool {
        matches!(&self.peers, Some(Ok(peers)) if peers.iter().any(|peer| peer.sync.running.as_ref().is_some_and(|run| run.alive)))
    }

    fn running_of(&self, id: &str) -> bool {
        matches!(&self.peers, Some(Ok(peers)) if peers.iter().any(|peer| &*peer.id == id && peer.sync.running.as_ref().is_some_and(|run| run.alive)))
    }

    fn schedule_poll(&mut self, ctx: &Context<Self>, millis: u32) {
        let link = ctx.link().clone();
        self.timer = Some(gloo::timers::callback::Timeout::new(millis, move || {
            link.send_message(PeerListMessage::Poll)
        }));
    }

    /// After a load: has the run that was asked for finished? Otherwise look again, a few times.
    fn check_waiting(&mut self, ctx: &Context<Self>) {
        let Some(waiting) = self.waiting.take() else {
            return;
        };
        if self.last_run_of(&waiting.id) != waiting.last_run {
            self.message = Some(PeerNotice::Sync(SyncNotice::Finished(waiting.name)));
        } else if self.running_of(&waiting.id) {
            // it has started: wait for its end as long as it takes (the page shows its progress)
            self.waiting = Some(Waiting { tries: 0, ..waiting });
        } else if waiting.tries + 1 >= WAIT_TRIES {
            self.message = Some(PeerNotice::Sync(SyncNotice::NotStarted(waiting.name)));
        } else {
            self.waiting = Some(Waiting {
                tries: waiting.tries + 1,
                ..waiting
            });
            self.schedule_poll(ctx, WAIT_STEP_MS);
        }
    }

    /// Reads the list and asks the other instances for their status.
    fn load(&mut self, ctx: &Context<Self>) {
        self.status_generation += 1;
        self.status = None;
        self.read_list(ctx, true);
    }

    /// Reads the list again and keeps the status (asking the other instances can take seconds per instance).
    fn refresh(&mut self, ctx: &Context<Self>) {
        self.read_list(ctx, false);
    }

    fn read_list(&mut self, ctx: &Context<Self>, with_status: bool) {
        self.generation += 1;
        let generation = self.generation;
        if let Some(access) = self.context.access() {
            ctx.link().send_future(async move {
                let peers = load_peers(&access).await;
                PeerListMessage::Loaded(generation, with_status, peers)
            });
        }
    }
}

impl Component for PeerList {
    type Message = PeerListMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let mut this = Self {
            context: AdminContext::new(ctx.link()),
            generation: 0,
            status_generation: 0,
            peers: None,
            status: None,
            issued: None,
            code_input: String::new(),
            busy: false,
            message: None,
            waiting: None,
            timer: None,
        };
        this.load(ctx);
        this
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            PeerListMessage::Loaded(generation, with_status, result) => {
                if generation != self.generation {
                    return false;
                }
                let any = matches!(&result, Ok(peers) if !peers.is_empty());
                self.peers = Some(result);
                self.check_waiting(ctx);
                if self.timer.is_none() && self.any_running() {
                    self.schedule_poll(ctx, RUNNING_STEP_MS);
                }
                if any && with_status {
                    let status_generation = self.status_generation;
                    if let Some(access) = self.context.access() {
                        ctx.link().send_future(async move {
                            PeerListMessage::StatusLoaded(status_generation, load_status(&access).await)
                        });
                    }
                }
            }
            PeerListMessage::StatusLoaded(generation, result) => {
                if generation != self.status_generation {
                    return false;
                }
                self.status = Some(result);
            }
            PeerListMessage::Issue => {
                let Some(access) = self.context.access() else {
                    return false;
                };
                self.busy = true;
                self.message = None;
                ctx.link()
                    .send_future(async move { PeerListMessage::Issued(issue_code(&access).await) });
            }
            PeerListMessage::Issued(result) => {
                self.busy = false;
                match result {
                    Ok(Ok(code)) => self.issued = Some(code),
                    Ok(Err(problem)) => self.message = Some(PeerNotice::CodeFailed(problem)),
                    Err(error) => self.message = Some(PeerNotice::Failed(error)),
                }
            }
            PeerListMessage::CodeInput(text) => self.code_input = text,
            PeerListMessage::Accept => {
                let code = self.code_input.trim().to_string();
                let Some(access) = self.context.access() else {
                    return false;
                };
                if code.is_empty() || self.busy {
                    return false;
                }
                self.busy = true;
                self.message = None;
                ctx.link()
                    .send_future(async move { PeerListMessage::Accepted(accept_code(&access, code).await) });
            }
            PeerListMessage::Accepted(result) => {
                self.busy = false;
                match result {
                    Ok(Ok(name)) => {
                        self.code_input = String::new();
                        self.message = Some(PeerNotice::Paired(name));
                        self.load(ctx);
                    }
                    Ok(Err(problem)) => self.message = Some(PeerNotice::PairingFailed(problem)),
                    Err(error) => self.message = Some(PeerNotice::Failed(error)),
                }
            }
            PeerListMessage::Remove(id, name) => {
                let Some(access) = self.context.access() else {
                    return false;
                };
                ctx.link().send_future(async move {
                    let removed = access
                        .graphql::<AdminRemovePeer>(admin_remove_peer::Variables { id: id.to_string() })
                        .await
                        .map(|d| d.remove_peer);
                    PeerListMessage::Removed(name, removed)
                });
                return false;
            }
            PeerListMessage::SyncDone(notice) => {
                if let SyncNotice::Requested(id, name) = &notice {
                    let last_run = self.last_run_of(id);
                    self.waiting = Some(Waiting {
                        id: id.clone(),
                        name: name.clone(),
                        last_run,
                        tries: 0,
                    });
                    self.schedule_poll(ctx, WAIT_STEP_MS);
                    self.message = Some(PeerNotice::Sync(notice));
                } else {
                    self.message = Some(PeerNotice::Sync(notice));
                    self.load(ctx);
                }
            }
            PeerListMessage::Poll => {
                self.timer = None;
                if self.waiting.is_some() || self.any_running() {
                    self.refresh(ctx);
                }
            }
            PeerListMessage::Removed(name, result) => {
                self.message = Some(match result {
                    Ok(true) => PeerNotice::Removed(name),
                    Ok(false) => PeerNotice::NotRemoved,
                    Err(error) => PeerNotice::Failed(error),
                });
                self.load(ctx);
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let link = ctx.link();
        let peers = match &self.peers {
            None => return loading("Lade Gegenstellen …"),
            Some(Err(error)) => return html! {<AdminPage>{error.render_error_message()}</AdminPage>},
            Some(Ok(peers)) => peers,
        };
        let on_sync_done = link.callback(PeerListMessage::SyncDone);
        let rows = peers.iter().map(|peer| {
            let status = match &self.status {
                None => "Prüfe …".to_string(),
                Some(Err(error)) => error.to_string(),
                Some(Ok(all)) => match all.get(&peer.id) {
                    Some(Status::Reachable { albums: Some(n) }) => format!("Erreichbar, {n} {}", if *n == 1 { "Album" } else { "Alben" }),
                    Some(Status::Reachable { albums: None }) => "Erreichbar".to_string(),
                    Some(Status::Problem(problem)) => problem.of_status().to_string(),
                    None => "Unbekannt".to_string(),
                },
            };
            let since = peer.created_at.map(|t| format!(", verbunden seit {}", date_time(t)));
            let remove = {
                let (id, name) = (peer.id.clone(), peer.name.clone());
                link.batch_callback(move |_: MouseEvent| {
                    let confirmed = web_sys::window()
                        .and_then(|w| {
                            w.confirm_with_message(&format!(
                                "Die Verbindung zu {name} wirklich trennen? Die andere Instanz meldet dann, dass sie den Zugang verloren hat, und muss die Verbindung auch trennen."
                            ))
                            .ok()
                        })
                        .unwrap_or(false);
                    confirmed.then(|| PeerListMessage::Remove(id.clone(), name.clone()))
                })
            };
            html_nested! {
                <ListItem key={peer.id.to_string()}>
                    <Flex space_items={[SpaceItems::Medium]}>
                        <FlexItem modifiers={[FlexModifier::Grow]}>
                            <strong>{peer.name.to_string()}</strong><br/>
                            {peer.base_url.to_string()}<br/>
                            {status}{since}
                        </FlexItem>
                        <FlexItem><Button variant={ButtonVariant::DangerSecondary} size={ButtonSize::Small} onclick={remove} label="Trennen"/></FlexItem>
                    </Flex>
                    <PeerSyncSection id={peer.id.clone()} name={peer.name.clone()}
                        sync={peer.sync.clone()} on_done={on_sync_done.clone()}/>
                </ListItem>
            }
        });
        let issue = link.callback(|_: MouseEvent| PeerListMessage::Issue);
        let code = self.issued.as_ref().map(|issued| {
            html! {
                <Stack gutter=true>
                    <div>{match issued.valid_until {
                        Some(until) => format!("Gilt einmal und bis {}. Gib den Code auf der anderen Instanz unter «Code der anderen Instanz» ein.", date_time(until)),
                        None => "Gilt einmal und 15 Minuten. Gib den Code auf der anderen Instanz unter «Code der anderen Instanz» ein.".to_string(),
                    }}</div>
                    <Clipboard readonly=true code=true variant={ClipboardVariant::Expanded} value={issued.code.to_string()}/>
                </Stack>
            }
        });
        let accept = link.callback(|e: SubmitEvent| {
            e.prevent_default();
            PeerListMessage::Accept
        });
        let on_code = link.callback(PeerListMessage::CodeInput);
        html! {
            <AdminPage>
                {self.message.as_ref().map(notice)}
                <Card>
                    <CardTitle>{"Verbundene Instanzen"}</CardTitle>
                    <CardBody>
                        if peers.is_empty() {
                            {"Diese Instanz ist mit keiner anderen verbunden."}
                        } else {
                            <List r#type={ListType::Bordered}>{for rows}</List>
                        }
                    </CardBody>
                </Card>
                <Card>
                    <CardTitle>{"Eine andere Instanz verbinden"}</CardTitle>
                    <CardBody>
                        <Stack gutter=true>
                            <div>{"Die eine Instanz erstellt einen Code, die andere gibt ihn ein. Danach kennen sich beide und können einander lesen."}</div>
                            <div>
                                <Button variant={ButtonVariant::Secondary} onclick={issue} disabled={self.busy} label="Code erstellen"/>
                            </div>
                            {code}
                            <Form onsubmit={accept}>
                                <FormGroup label="Code der anderen Instanz">
                                    <Flex space_items={[SpaceItems::Small]}>
                                        <FlexItem><TextInput value={self.code_input.clone()} placeholder="raoa-pair:…" onchange={on_code}/></FlexItem>
                                        <FlexItem><Button r#type={ButtonType::Submit} variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={self.busy || self.code_input.trim().is_empty()} label="Verbinden"/></FlexItem>
                                    </Flex>
                                </FormGroup>
                            </Form>
                        </Stack>
                    </CardBody>
                </Card>
            </AdminPage>
        }
    }
}
