//! The synchronization with one paired instance: whether the coordinator fetches its albums, which new albums it
//! takes, how the last run went and which albums both instances have changed.
//!
//! The fetching is done by the coordinator; this only shows its result and keeps the settings of the pairing.
//! A conflict is not solved here: nothing is merged. The page names the album and the two addresses, and the
//! person clones this instance, pulls the other one, merges and pushes back.

use crate::{
    components::admin::AdminContext,
    data::{
        server_api::graphql::model::{
            admin_current_user_id, admin_set_peer_sync, admin_sync_peer_now, sync_create_password, AdminCurrentUserId,
            AdminSetPeerSync, AdminSyncPeerNow, SyncCreatePassword,
        },
        DataAccess, DataAccessError,
    },
    pages::sync::script::base_url,
    utils::locale::{date_time, time},
};
use chrono::{DateTime, NaiveDate, Utc};
use patternfly_yew::prelude::{
    Button, ButtonSize, ButtonType, ButtonVariant, Checkbox, CheckboxState, Clipboard, ClipboardVariant,
    Color as LabelColor, ExpandableSection, Form, FormGroup, Label, Stack, TextInput, TextInputType,
};
use std::{
    collections::HashMap,
    fmt::{self, Display},
};
use yew::{html, Callback, Component, Context, Html, Properties, SubmitEvent};

/// Why the last run could not even start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncProblem {
    Unreachable,
    Rejected,
    NotConfigured,
    Error,
}

impl Display for SyncProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SyncProblem::Unreachable => "Die andere Instanz hat nicht geantwortet.",
            SyncProblem::Rejected => "Die andere Instanz hat den Zugang abgelehnt (dort getrennt?).",
            SyncProblem::NotConfigured => "Der Schlüssel für Gegenstellen fehlt oder passt nicht mehr: neu verbinden.",
            SyncProblem::Error => "Unbekannter Fehler, Näheres steht im Log des Coordinators.",
        })
    }
}

/// An album that both instances have changed.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncConflict {
    pub album_id: Box<str>,
    pub path: Box<str>,
    pub local_head: Option<Box<str>>,
    pub remote_head: Option<Box<str>>,
}

/// An album that could not be fetched in the last run.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncFailure {
    pub path: Box<str>,
    pub message: Option<Box<str>>,
}

/// The run that the coordinator is doing now.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncRun {
    /// milliseconds
    pub since: i64,
    /// the last sign of life of the coordinator (milliseconds)
    pub last_seen: i64,
    /// false: no sign of life for minutes, the coordinator was stopped during the run
    pub alive: bool,
    pub done: i64,
    /// `None` while it still asks the other instance for its albums
    pub total: Option<i64>,
}

/// How long something has been going on, for "seit …".
fn elapsed(since: i64, now: i64) -> String {
    let minutes = (now - since).max(0) / 60_000;
    match minutes {
        0 => "weniger als einer Minute".to_string(),
        1 => "1 Minute".to_string(),
        2..=59 => format!("{minutes} Minuten"),
        _ => {
            let (hours, minutes) = (minutes / 60, minutes % 60);
            let hours = if hours == 1 {
                "1 Stunde".to_string()
            } else {
                format!("{hours} Stunden")
            };
            if minutes == 0 {
                hours
            } else {
                format!("{hours} {minutes} Min.")
            }
        }
    }
}

/// Whether a run is going on.
#[derive(Debug, PartialEq)]
enum RunState<'a> {
    Running(&'a SyncRun),
    /// the coordinator stopped giving signs of life during the run
    Interrupted(&'a SyncRun),
    Idle,
    Off,
}

impl RunState<'_> {
    fn of(sync: &SyncInfo) -> RunState<'_> {
        match &sync.running {
            Some(run) if sync.is_running() => RunState::Running(run),
            Some(run) => RunState::Interrupted(run),
            None if sync.enabled => RunState::Idle,
            None => RunState::Off,
        }
    }

    fn label(&self) -> (&'static str, LabelColor) {
        match self {
            RunState::Running(_) => ("Läuft", LabelColor::Blue),
            RunState::Interrupted(_) => ("Unterbrochen", LabelColor::Orange),
            RunState::Idle | RunState::Off => ("Läuft nicht", LabelColor::Grey),
        }
    }

    /// The sentence under the label (`now` in milliseconds; formats times in the browser's language).
    fn text(&self, now: i64) -> String {
        match self {
            RunState::Running(run) => {
                // the time alone is not clear for a run that started on another day
                let since = if now - run.since < 12 * 3600 * 1000 {
                    time(run.since)
                } else {
                    date_time(run.since)
                };
                format!("Seit {since} ({}), {}.", elapsed(run.since, now), progress(run))
            }
            RunState::Interrupted(run) => format!(
                "Der Lauf von {} meldet sich seit {} nicht mehr (der Coordinator wurde wohl neu gestartet). Der nächste Lauf beginnt von vorn.",
                date_time(run.since),
                time(run.last_seen)
            ),
            RunState::Idle => "Der nächste Lauf beginnt nach der eingestellten Pause des Coordinators oder sobald die andere Instanz Neues meldet.".to_string(),
            // the summary says so already
            RunState::Off => String::new(),
        }
    }
}

/// How far a run is.
fn progress(run: &SyncRun) -> String {
    match run.total {
        None => "fragt die andere Instanz nach ihren Alben".to_string(),
        Some(total) => format!("{} von {total} Alben erledigt", run.done),
    }
}

/// The settings of the synchronization and the result of the last run.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SyncInfo {
    pub enabled: bool,
    pub new_album_limit: Option<i64>,
    pub new_albums_since: Option<DateTime<Utc>>,
    pub parallel_transfers: Option<i64>,
    /// milliseconds
    pub last_run: Option<i64>,
    /// milliseconds
    pub last_success: Option<i64>,
    pub problem: Option<SyncProblem>,
    pub in_sync: i64,
    pub updated: i64,
    pub ahead: i64,
    pub not_selected: i64,
    pub repacking: i64,
    pub conflicts: Box<[SyncConflict]>,
    pub failures: Box<[SyncFailure]>,
    pub running: Option<SyncRun>,
}

impl SyncInfo {
    /// A run is going on and gives signs of life.
    pub fn is_running(&self) -> bool {
        self.running.as_ref().is_some_and(|run| run.alive)
    }
}

/// What the page tells after saving.
#[derive(Clone, Debug)]
pub enum SyncNotice {
    Saved(Box<str>),
    /// a run was asked for: the id of the pairing and its name
    Requested(Box<str>, Box<str>),
    /// the run asked for has finished
    Finished(Box<str>),
    /// the run asked for has not started in the time that the page waits
    NotStarted(Box<str>),
    Failed(DataAccessError),
}

impl Display for SyncNotice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SyncNotice::Saved(name) => write!(f, "Synchronisation mit {name} gespeichert"),
            SyncNotice::Requested(_, name) => write!(f, "Synchronisation mit {name} angefordert, das Ergebnis erscheint gleich"),
            SyncNotice::Finished(name) => write!(f, "Synchronisation mit {name} abgeschlossen"),
            SyncNotice::NotStarted(name) => write!(
                f,
                "Der Coordinator hat die Synchronisation mit {name} nach einer Minute noch nicht begonnen. Ob sie läuft, zeigt die Gegenstelle, sobald die Seite neu geladen wird."
            ),
            SyncNotice::Failed(error) => write!(f, "{error}"),
        }
    }
}

const DAY_FORMAT: &str = "%Y-%m-%d";

fn to_day_input(time: Option<DateTime<Utc>>) -> String {
    time.map(|t| t.format(DAY_FORMAT).to_string()).unwrap_or_default()
}

fn from_day_input(text: &str) -> Option<DateTime<Utc>> {
    NaiveDate::parse_from_str(text, DAY_FORMAT)
        .ok()?
        .and_hms_opt(0, 0, 0)
        .map(|t| t.and_utc())
}

/// A number of a form field: empty is none, text that is not a number is `Err`.
fn number_input(text: &str) -> Result<Option<i64>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<i64>().ok().filter(|n| *n >= 0).map(Some).ok_or(())
}

/// The first characters of a commit id.
fn short(id: Option<&str>) -> &str {
    id.map(|id| id.get(..8).unwrap_or(id)).unwrap_or("-")
}

/// How the last run went, in a sentence.
fn summary(sync: &SyncInfo) -> String {
    let Some(last_run) = sync.last_run else {
        return if sync.enabled {
            "Eingeschaltet, es gab noch keinen Lauf.".to_string()
        } else {
            "Ausgeschaltet: von dieser Instanz werden keine Alben geholt.".to_string()
        };
    };
    let mut text = format!(
        "Letzter Lauf {}: {} gleich, {} geholt, {} weiter hier (die andere Seite holt sie), {} nicht ausgewählt",
        date_time(last_run),
        sync.in_sync,
        sync.updated,
        sync.ahead,
        sync.not_selected
    );
    if sync.repacking > 0 {
        // told by the other instance itself or by the lock of the repack job here, not concluded from an error
        text.push_str(&format!(
            ", {} nicht geholt, weil sie gerade neu gepackt werden (nächster Lauf)",
            sync.repacking
        ));
    }
    if !sync.enabled {
        text.push_str(". Zurzeit ausgeschaltet");
    }
    text
}

/// The valid values of the form.
struct FormValues {
    limit: Option<i64>,
    since: Option<DateTime<Utc>>,
    parallel: Option<i64>,
}

#[derive(Properties, PartialEq, Clone)]
pub struct SyncProps {
    pub id: Box<str>,
    pub name: Box<str>,
    pub sync: SyncInfo,
    /// told when the settings were saved or the save failed
    pub on_done: Callback<SyncNotice>,
}

/// The settings and the result of one pairing.
pub struct PeerSyncSection {
    context: AdminContext,
    enabled: bool,
    limit: String,
    since: String,
    parallel: String,
    busy: bool,
    /// per album with a conflict: the access that the person asked for to solve it
    grants: HashMap<Box<str>, Grant>,
}

/// A temporary access to one album of this instance, to clone it and push the merge.
#[derive(Clone, Debug, PartialEq)]
pub struct Grant {
    url: Box<str>,
    /// milliseconds
    valid_until: i64,
}

/// How long the access for solving a conflict is valid (seconds).
const GRANT_SECONDS: i64 = 3600;

/// A temporary password of the person, and the address of the album with it.
async fn create_grant(access: &DataAccess, album_id: &str, path: &str) -> Result<Grant, DataAccessError> {
    let password = access
        .graphql::<SyncCreatePassword>(sync_create_password::Variables {
            duration: Some(GRANT_SECONDS),
            title: format!("Konflikt {path}"),
        })
        .await?
        .create_temporary_password
        .ok_or(DataAccessError::NoSyncPassword)?;
    let user = access
        .graphql::<AdminCurrentUserId>(admin_current_user_id::Variables {})
        .await?
        .current_user
        .ok_or(DataAccessError::NotSignedIn)?
        .id;
    let origin = web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .ok_or(DataAccessError::UnknownOrigin)?;
    let base = base_url(&origin, &user, &password.password).map_err(DataAccessError::Address)?;
    Ok(Grant {
        url: format!("{base}/{album_id}").into(),
        valid_until: password.valid_until.as_ref().timestamp_millis(),
    })
}

pub enum SyncMessage {
    Enabled(bool),
    Limit(String),
    Since(String),
    Parallel(String),
    Save,
    Saved(Result<(), DataAccessError>),
    /// "Jetzt synchronisieren"
    SyncNow,
    SyncRequested(Result<(), DataAccessError>),
    /// the person wants to solve the conflict of the album (id, path)
    Grant(Box<str>, Box<str>),
    Granted(Box<str>, Result<Grant, DataAccessError>),
}

impl PeerSyncSection {
    fn reset(&mut self, sync: &SyncInfo) {
        self.enabled = sync.enabled;
        self.limit = sync.new_album_limit.map(|n| n.to_string()).unwrap_or_default();
        self.since = to_day_input(sync.new_albums_since);
        self.parallel = sync.parallel_transfers.map(|n| n.to_string()).unwrap_or_default();
    }

    /// The values of the form: `None` while a field holds something that is not valid.
    fn values(&self) -> Option<FormValues> {
        let limit = number_input(&self.limit).ok()?;
        let parallel = number_input(&self.parallel).ok()?.filter(|n| *n >= 1);
        if !self.parallel.trim().is_empty() && parallel.is_none() {
            return None;
        }
        let since = if self.since.trim().is_empty() {
            None
        } else {
            Some(from_day_input(self.since.trim())?)
        };
        Some(FormValues { limit, since, parallel })
    }
}

impl Component for PeerSyncSection {
    type Message = SyncMessage;
    type Properties = SyncProps;

    fn create(ctx: &Context<Self>) -> Self {
        let mut this = Self {
            context: AdminContext::new(ctx.link()),
            enabled: false,
            limit: String::new(),
            since: String::new(),
            parallel: String::new(),
            busy: false,
            grants: HashMap::new(),
        };
        this.reset(&ctx.props().sync);
        this
    }

    fn changed(&mut self, ctx: &Context<Self>, old: &Self::Properties) -> bool {
        if old.sync != ctx.props().sync {
            self.reset(&ctx.props().sync);
        }
        true
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            SyncMessage::Enabled(enabled) => self.enabled = enabled,
            SyncMessage::Limit(text) => self.limit = text,
            SyncMessage::Since(text) => self.since = text,
            SyncMessage::Parallel(text) => self.parallel = text,
            SyncMessage::Save => {
                let (Some(values), Some(access)) = (self.values(), self.context.access()) else {
                    return false;
                };
                self.busy = true;
                let variables = admin_set_peer_sync::Variables {
                    id: ctx.props().id.to_string(),
                    enabled: self.enabled,
                    new_album_limit: values.limit,
                    new_albums_since: values.since.map(Into::into),
                    parallel_transfers: values.parallel,
                };
                ctx.link().send_future(async move {
                    SyncMessage::Saved(access.graphql::<AdminSetPeerSync>(variables).await.map(|_| ()))
                });
            }
            SyncMessage::SyncNow => {
                let Some(access) = self.context.access() else {
                    return false;
                };
                self.busy = true;
                let id = ctx.props().id.to_string();
                ctx.link().send_future(async move {
                    SyncMessage::SyncRequested(
                        access
                            .graphql::<AdminSyncPeerNow>(admin_sync_peer_now::Variables { id })
                            .await
                            .map(|_| ()),
                    )
                });
            }
            SyncMessage::Grant(album_id, path) => {
                let Some(access) = self.context.access() else {
                    return false;
                };
                self.busy = true;
                ctx.link().send_future(async move {
                    let grant = create_grant(&access, &album_id, &path).await;
                    SyncMessage::Granted(album_id, grant)
                });
            }
            SyncMessage::Granted(album_id, result) => {
                self.busy = false;
                match result {
                    Ok(grant) => {
                        self.grants.insert(album_id, grant);
                    }
                    Err(error) => ctx.props().on_done.emit(SyncNotice::Failed(error)),
                }
            }
            SyncMessage::SyncRequested(result) => {
                self.busy = false;
                ctx.props().on_done.emit(match result {
                    Ok(()) => SyncNotice::Requested(ctx.props().id.clone(), ctx.props().name.clone()),
                    Err(error) => SyncNotice::Failed(error),
                });
            }
            SyncMessage::Saved(result) => {
                self.busy = false;
                ctx.props().on_done.emit(match result {
                    Ok(()) => SyncNotice::Saved(ctx.props().name.clone()),
                    Err(error) => SyncNotice::Failed(error),
                });
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let link = ctx.link();
        let props = ctx.props();
        let sync = &props.sync;
        let conflicts = sync.conflicts.iter().map(|conflict| {
            let album_id = conflict.album_id.clone();
            let path = conflict.path.clone();
            let ask = link.callback(move |_| SyncMessage::Grant(album_id.clone(), path.clone()));
            let access = match self.grants.get(&conflict.album_id) {
                None => html! {
                    <div>
                        <Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} onclick={ask}
                            disabled={self.busy} label="Zugang zum Lösen erzeugen"/>
                        {" Gilt eine Stunde und nur für dich."}
                    </div>
                },
                Some(grant) => {
                    let commands = format!(
                        "git clone {} konflikt && cd konflikt\ngit fetch origin +refs/raoa/peer/{}/master:refs/remotes/andere/master\ngit merge refs/remotes/andere/master\n# Konflikte beheben und festschreiben, dann:\ngit push origin HEAD:master",
                        grant.url, props.id
                    );
                    html! {
                        <Stack gutter=true>
                            <div>{format!("Der Zugang gilt bis {}. Der Stand der anderen Instanz liegt hier schon bereit, die Befehle holen ihn von dieser Instanz:", date_time(grant.valid_until))}</div>
                            <Clipboard readonly=true code=true variant={ClipboardVariant::Expanded} value={commands}/>
                        </Stack>
                    }
                }
            };
            html! {
                <Stack gutter=true>
                    <div>
                        <strong>{format!("Konflikt: {}", conflict.path)}</strong><br/>
                        {format!(
                            "Beide Instanzen haben Änderungen, die der anderen fehlen (hier {}, dort {}). Es wird nichts zusammengeführt: diesen Stand klonen, den der anderen Instanz dazuholen, zusammenführen und hierher zurückschieben. Danach läuft der Abgleich von selbst weiter.",
                            short(conflict.local_head.as_deref()),
                            short(conflict.remote_head.as_deref())
                        )}
                    </div>
                    {access}
                </Stack>
            }
        });
        let failures = sync.failures.iter().map(|failure| {
            html! {
                <div>{format!("Fehler bei {}: {}", failure.path, failure.message.as_deref().unwrap_or("unbekannt"))}</div>
            }
        });
        let save = link.callback(|e: SubmitEvent| {
            e.prevent_default();
            SyncMessage::Save
        });
        let valid = self.values().is_some();
        let run_state = RunState::of(sync);
        let (state, color) = run_state.label();
        let state_text = run_state.text(js_sys::Date::now() as i64);
        html! {
            <Stack gutter=true>
                <div>
                    <strong>{"Synchronisation"}</strong>{" "}<Label label={state} color={color} compact=true/><br/>
                    if !state_text.is_empty() {
                        {state_text}<br/>
                    }
                    {summary(sync)}
                    if let Some(problem) = sync.problem {
                        <br/>{format!("Der letzte Lauf konnte nicht starten. {problem}")}
                    }
                    if !sync.failures.is_empty() {
                        <br/>{match sync.failures.len() {
                            1 => "1 Album konnte nicht geholt werden, der nächste Lauf versucht es wieder.".to_string(),
                            n => format!("{n} Alben konnten nicht geholt werden, der nächste Lauf versucht es wieder."),
                        }}
                    }
                </div>
                <div>
                    <Button variant={ButtonVariant::Secondary} size={ButtonSize::Small}
                        onclick={link.callback(|_| SyncMessage::SyncNow)}
                        disabled={self.busy || !sync.enabled} label="Jetzt synchronisieren"/>
                    if !sync.enabled {
                        {" Zuerst unter «Einstellungen ändern» einschalten und speichern."}
                    }
                </div>
                {for conflicts}
                {for failures}
                <ExpandableSection toggle_text_hidden="Einstellungen ändern" toggle_text_expanded="Einstellungen verbergen">
                <Form onsubmit={save}>
                    <Checkbox checked={self.enabled} label="Alben von dieser Instanz holen"
                        onchange={link.callback(|state: CheckboxState| SyncMessage::Enabled(state == CheckboxState::Checked))}/>
                    <FormGroup label="Nur die neuesten so vielen Alben holen (leer = alle)">
                        <TextInput r#type={TextInputType::Number} value={self.limit.clone()}
                            onchange={link.callback(SyncMessage::Limit)}/>
                    </FormGroup>
                    <FormGroup label="Nur Alben, die nicht älter sind als (leer = beliebig)">
                        <TextInput r#type={TextInputType::Date} value={self.since.clone()}
                            onchange={link.callback(SyncMessage::Since)}/>
                    </FormGroup>
                    <FormGroup label="Alben gleichzeitig holen (leer = Standard des Coordinators)">
                        <TextInput r#type={TextInputType::Number} value={self.parallel.clone()}
                            onchange={link.callback(SyncMessage::Parallel)}/>
                    </FormGroup>
                    <div>{"Vorhandene Alben werden immer nachgeführt, nichts wird je entfernt. Die Auswahl gilt nur für Alben, die diese Instanz noch nicht hat. Die Gegenseite holt die Alben dieser Instanz selbst."}</div>
                    <div>
                        <Button r#type={ButtonType::Submit} variant={ButtonVariant::Primary} size={ButtonSize::Small}
                            disabled={self.busy || !valid} label="Speichern"/>
                    </div>
                </Form>
                </ExpandableSection>
            </Stack>
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_the_form() {
        assert_eq!(number_input(""), Ok(None));
        assert_eq!(number_input("  "), Ok(None));
        assert_eq!(number_input(" 20 "), Ok(Some(20)));
        assert_eq!(number_input("0"), Ok(Some(0)));
        assert_eq!(number_input("-1"), Err(()));
        assert_eq!(number_input("zwei"), Err(()));
    }

    #[test]
    fn days_of_the_form() {
        let day = from_day_input("2026-03-05").expect("a date");
        assert_eq!(to_day_input(Some(day)), "2026-03-05");
        assert_eq!(to_day_input(None), "");
        assert!(from_day_input("5.3.2026").is_none());
        assert!(from_day_input("").is_none());
    }

    #[test]
    fn short_commit_ids() {
        assert_eq!(short(Some("0123456789abcdef")), "01234567");
        assert_eq!(short(Some("abc")), "abc");
        assert_eq!(short(None), "-");
    }

    #[test]
    fn elapsed_times() {
        let minute = 60_000;
        assert_eq!(elapsed(0, 30_000), "weniger als einer Minute");
        assert_eq!(elapsed(0, minute), "1 Minute");
        assert_eq!(elapsed(0, 59 * minute), "59 Minuten");
        assert_eq!(elapsed(0, 60 * minute), "1 Stunde");
        assert_eq!(elapsed(0, 125 * minute), "2 Stunden 5 Min.");
        assert_eq!(elapsed(minute, 0), "weniger als einer Minute", "a clock that is behind");
    }

    #[test]
    fn state_of_a_run() {
        let run = SyncRun {
            since: 0,
            last_seen: 0,
            alive: true,
            done: 3,
            total: Some(120),
        };
        let running = SyncInfo {
            enabled: true,
            running: Some(run.clone()),
            ..SyncInfo::default()
        };
        assert_eq!(RunState::of(&running), RunState::Running(&run));
        assert_eq!(RunState::of(&running).label().0, "Läuft");
        assert_eq!(progress(&run), "3 von 120 Alben erledigt");
        assert_eq!(
            progress(&SyncRun {
                total: None,
                ..run.clone()
            }),
            "fragt die andere Instanz nach ihren Alben"
        );
        let dead = SyncRun { alive: false, ..run };
        let interrupted = SyncInfo {
            running: Some(dead.clone()),
            ..running.clone()
        };
        assert_eq!(RunState::of(&interrupted), RunState::Interrupted(&dead));
        assert_eq!(RunState::of(&interrupted).label().0, "Unterbrochen");
        let idle = SyncInfo {
            running: None,
            ..running
        };
        assert_eq!(RunState::of(&idle), RunState::Idle);
        assert_eq!(RunState::of(&SyncInfo::default()), RunState::Off);
    }

    #[test]
    fn summary_of_a_pairing_that_never_ran() {
        assert!(summary(&SyncInfo::default()).starts_with("Ausgeschaltet"));
        let on = SyncInfo {
            enabled: true,
            ..SyncInfo::default()
        };
        assert!(summary(&on).starts_with("Eingeschaltet"));
    }
}
