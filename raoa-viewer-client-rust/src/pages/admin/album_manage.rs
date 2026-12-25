use crate::{
    components::{
        admin::{loading, notice, AdminContext, AdminNotice, AdminPage},
        check_list::CheckList,
    },
    data::{
        server_api::graphql::model::{
            admin_update_credentials, album_manage_update, album_settings, overview_current_user,
            refresh_album_results, AdminUpdateCredentials, AlbumManageUpdate, AlbumSettings, OverviewCurrentUser,
            RefreshAlbumResults,
        },
        DataAccess, DataAccessError,
    },
    pages::app::routing::{AlbumRoute, AppRoute},
};
use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};
use patternfly_yew::prelude::{
    Button, ButtonSize, ButtonVariant, Card, CardBody, CardTitle, Flex, FlexItem, SpaceItems, Tab, Tabs, TextInput,
    TextInputType,
};
use std::{collections::HashSet, rc::Rc};
use yew::{html, platform::spawn_local, Component, Context, Html, Properties};
use yew_nested_router::components::Link;

/// Name of the label with the id of the competition of Swiss Equestrian.
const FNCH_COMPETITION_ID: &str = "fnch-competition-id";
/// Name of the label with the event at timescoring (`FRA/HARAS.20250917.20250921`).
pub const TIMESCORING_EVENT: &str = "timescoring-event";
/// The format of an `<input type="datetime-local">`.
pub(crate) const INPUT_FORMAT: &str = "%Y-%m-%dT%H:%M";

#[derive(Clone, PartialEq)]
pub struct AlbumData {
    name: String,
    users: HashSet<Box<str>>,
    groups: HashSet<Box<str>>,
    /// the id of the competition, empty = none
    fnch: String,
    /// the event at timescoring, empty = none
    timescoring: String,
    /// the time of the auto-add in local time as the input shows it, empty = none
    autoadd: String,
    all_users: Rc<[(Box<str>, Box<str>)]>,
    all_groups: Rc<[(Box<str>, Box<str>)]>,
    /// may change who sees the album (a manager of the users); an editor changes only the details
    manage_rights: bool,
}

/// The auto-add time in local time rounded to the quarter hour, as the input wants it.
pub(crate) fn to_input(time: DateTime<Utc>) -> String {
    let local = time.with_timezone(&Local).naive_local();
    let seconds = local.and_utc().timestamp();
    let rounded = (seconds + 450).div_euclid(900) * 900;
    DateTime::from_timestamp(rounded, 0)
        .map(|t| t.naive_utc().format(INPUT_FORMAT).to_string())
        .unwrap_or_default()
}

pub(crate) fn from_input(text: &str) -> Option<DateTime<Utc>> {
    let naive = NaiveDateTime::parse_from_str(text, INPUT_FORMAT).ok()?;
    Some(Local.from_local_datetime(&naive).earliest()?.with_timezone(&Utc))
}

async fn load(access: &DataAccess, id: &str) -> Result<AlbumData, DataAccessError> {
    let data = access
        .graphql::<AlbumSettings>(album_settings::Variables {
            album_id: id.to_string(),
        })
        .await?;
    let album = data
        .album_by_id
        .ok_or_else(|| DataAccessError::AlbumNotFound(id.into()))?;
    let manage_rights = access
        .graphql::<OverviewCurrentUser>(overview_current_user::Variables {})
        .await?
        .current_user
        .is_some_and(|u| u.can_manage_users.unwrap_or(false));
    let mut all_users: Vec<(Box<str>, Box<str>)> = data
        .list_users
        .into_iter()
        .map(|u| {
            let info = u.info.as_ref();
            let name = info.and_then(|i| i.name.clone()).unwrap_or_else(|| u.id.clone());
            let label = match info.and_then(|i| i.email.clone()) {
                Some(email) => format!("{name} ({email})"),
                None => name,
            };
            (u.id.into(), label.into())
        })
        .collect();
    all_users.sort_by_key(|u| u.1.to_lowercase());
    let mut all_groups: Vec<(Box<str>, Box<str>)> = data
        .list_groups
        .into_iter()
        .map(|g| (g.id.into(), g.name.into()))
        .collect();
    all_groups.sort_by_key(|g| g.1.to_lowercase());
    Ok(AlbumData {
        name: album.name.unwrap_or_else(|| id.to_string()),
        users: album.can_accessed_by_user.into_iter().map(|u| u.id.into()).collect(),
        groups: album.can_accessed_by_group.into_iter().map(|g| g.id.into()).collect(),
        fnch: album
            .labels
            .iter()
            .find(|l| l.label_name == FNCH_COMPETITION_ID)
            .map(|l| l.label_value.clone())
            .unwrap_or_default(),
        timescoring: album
            .labels
            .iter()
            .find(|l| l.label_name == TIMESCORING_EVENT)
            .map(|l| l.label_value.clone())
            .unwrap_or_default(),
        autoadd: album
            .autoadd_dates
            .first()
            .map(|t| to_input(*t.as_ref()))
            .unwrap_or_default(),
        all_users: all_users.into(),
        all_groups: all_groups.into(),
        manage_rights,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Details,
    Users,
    Groups,
}

/// Writes the differences between the draft and the stored state.
async fn save(access: &DataAccess, id: &str, before: &AlbumData, edit: &AlbumData) -> Result<(), DataAccessError> {
    let id = id.to_string();
    let user_updates: Vec<_> = edit
        .users
        .symmetric_difference(&before.users)
        .map(|user| admin_update_credentials::SingleUserVisibilityUpdate {
            user_id: user.to_string(),
            album_id: id.clone(),
            is_member: edit.users.contains(user),
        })
        .collect();
    let group_updates: Vec<_> = edit
        .groups
        .symmetric_difference(&before.groups)
        .map(|group| admin_update_credentials::SingleGroupVisibilityUpdate {
            group_id: group.to_string(),
            album_id: id.clone(),
            is_member: edit.groups.contains(group),
        })
        .collect();
    if !user_updates.is_empty() || !group_updates.is_empty() {
        access
            .graphql::<AdminUpdateCredentials>(admin_update_credentials::Variables {
                update: admin_update_credentials::CredentialUpgrade {
                    user_updates,
                    group_updates,
                    group_membership_updates: Vec::new(),
                },
            })
            .await?;
    }
    if edit.name != before.name
        || edit.fnch != before.fnch
        || edit.timescoring != before.timescoring
        || edit.autoadd != before.autoadd
    {
        let mut new_labels = Vec::new();
        let mut remove_labels = Vec::new();
        for (name, now, was) in [
            (FNCH_COMPETITION_ID, edit.fnch.trim(), before.fnch.trim()),
            (TIMESCORING_EVENT, edit.timescoring.trim(), before.timescoring.trim()),
        ] {
            if now == was {
                continue;
            }
            if now.is_empty() {
                remove_labels.push(name.to_string());
            } else {
                new_labels.push(album_manage_update::LabelInput {
                    label_name: name.to_string(),
                    label_value: now.to_string(),
                });
            }
        }
        let autoadd = if edit.autoadd == before.autoadd {
            None
        } else {
            Some(from_input(&edit.autoadd).into_iter().map(Into::into).collect())
        };
        access
            .graphql::<AlbumManageUpdate>(album_manage_update::Variables {
                id: id.clone(),
                update: album_manage_update::AlbumUpdate {
                    new_album_title: (edit.name != before.name && !edit.name.trim().is_empty())
                        .then(|| edit.name.trim().to_string()),
                    new_title_entry: None,
                    new_labels,
                    remove_labels,
                    autoadd,
                },
            })
            .await?;
    }
    Ok(())
}

#[derive(Properties, PartialEq)]
pub struct AlbumManageProps {
    pub id: String,
}

/// The settings of one album: auto-add time, competition id and who may see it.
pub struct AlbumManage {
    context: AdminContext,
    /// number of the last load; an answer of an older load is dropped
    generation: u32,
    original: Option<Result<AlbumData, DataAccessError>>,
    draft: Option<AlbumData>,
    tab: Section,
    message: Option<AdminNotice>,
}

pub enum AlbumManageMessage {
    Loaded(u32, Result<AlbumData, DataAccessError>),
    /// a change of the draft
    Edit(Box<dyn FnOnce(&mut AlbumData)>),
    Tab(Section),
    Save,
    Saved(Result<(), DataAccessError>),
    Discard,
    /// ask the external sources (results, riders) of the saved labels now
    RefreshResults,
    ResultsRefreshed(Result<bool, DataAccessError>),
}

impl AlbumManage {
    fn load(&mut self, ctx: &Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        if let Some(access) = self.context.access() {
            let id = ctx.props().id.clone();
            ctx.link()
                .send_future(async move { AlbumManageMessage::Loaded(generation, load(&access, &id).await) });
        }
    }
}

impl Component for AlbumManage {
    type Message = AlbumManageMessage;
    type Properties = AlbumManageProps;

    fn create(ctx: &Context<Self>) -> Self {
        let mut this = Self {
            context: AdminContext::new(ctx.link()),
            generation: 0,
            original: None,
            draft: None,
            tab: Section::Details,
            message: None,
        };
        this.load(ctx);
        this
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        if old_props.id != ctx.props().id {
            self.load(ctx);
        }
        true
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            AlbumManageMessage::Loaded(generation, result) => {
                if generation != self.generation {
                    return false;
                }
                self.draft = result.as_ref().ok().cloned();
                self.original = Some(result);
            }
            AlbumManageMessage::Edit(apply) => {
                let Some(data) = &mut self.draft else {
                    return false;
                };
                apply(data);
            }
            AlbumManageMessage::Tab(tab) => self.tab = tab,
            AlbumManageMessage::Save => {
                let (Some(access), Some(Ok(before)), Some(edit)) = (self.context.access(), &self.original, &self.draft)
                else {
                    return false;
                };
                let (before, edit, id) = (before.clone(), edit.clone(), ctx.props().id.clone());
                ctx.link().send_future(async move {
                    let result = save(&access, &id, &before, &edit).await;
                    if result.is_ok() {
                        // the stored details (title in the header, album list) follow
                        // the server writes the new title and labels into its index a few seconds after the change:
                        // ask again until the stored details match what was saved (a changed label alone, say the
                        // timescoring event, left the stored details with the old label after the first answer)
                        let wanted = edit.name.trim().to_string();
                        let (fnch, timescoring) = (edit.fnch.trim().to_string(), edit.timescoring.trim().to_string());
                        spawn_local(async move {
                            for _ in 0..10 {
                                if let Ok(Some(album)) = access.refresh_album_details(&id).await {
                                    if (wanted.is_empty() || *album.name == *wanted)
                                        && album.fnch_album_id.as_deref().unwrap_or_default() == fnch
                                        && album.timescoring_event.as_deref().unwrap_or_default() == timescoring
                                    {
                                        break;
                                    }
                                }
                                yew::platform::time::sleep(std::time::Duration::from_secs(3)).await;
                            }
                        });
                    }
                    AlbumManageMessage::Saved(result)
                });
                return false;
            }
            AlbumManageMessage::Saved(result) => match result {
                Ok(()) => {
                    self.message = Some(AdminNotice::Saved);
                    self.load(ctx);
                }
                Err(e) => self.message = Some(AdminNotice::Failed(e)),
            },
            AlbumManageMessage::RefreshResults => {
                let Some(access) = self.context.access() else {
                    return false;
                };
                let id = ctx.props().id.clone();
                ctx.link().send_future(async move {
                    AlbumManageMessage::ResultsRefreshed(
                        access
                            .graphql::<RefreshAlbumResults>(refresh_album_results::Variables { album_id: id })
                            .await
                            .map(|data| data.refresh_album_results),
                    )
                });
                self.message = None;
            }
            AlbumManageMessage::ResultsRefreshed(result) => {
                self.message = Some(match result {
                    Ok(found) => AdminNotice::ResultsRefreshed(found),
                    Err(e) => AdminNotice::Failed(e),
                })
            }
            AlbumManageMessage::Discard => {
                if let Some(Ok(before)) = &self.original {
                    self.draft = Some(before.clone());
                }
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let (Some(Ok(before)), Some(edit)) = (&self.original, &self.draft) else {
            return match &self.original {
                Some(Err(error)) => error.render_error_message(),
                _ => loading("Lade Album …"),
            };
        };
        let link = ctx.link();
        let toggle = |select: fn(&mut AlbumData) -> &mut HashSet<Box<str>>| {
            link.callback(move |id: Box<str>| {
                AlbumManageMessage::Edit(Box::new(move |data| {
                    let set = select(data);
                    if !set.remove(&id) {
                        set.insert(id);
                    }
                }))
            })
        };
        let text = |apply: fn(&mut AlbumData, String)| {
            link.callback(move |value: String| AlbumManageMessage::Edit(Box::new(move |data| apply(data, value))))
        };
        let changed = edit != before;
        let save = link.callback(|_| AlbumManageMessage::Save);
        let discard = link.callback(|_| AlbumManageMessage::Discard);
        // the viewer reads the saved labels, so the button counts only for labels that are saved
        let has_source = !before.fnch.trim().is_empty() || !before.timescoring.trim().is_empty();
        let refresh = link.callback(|_| AlbumManageMessage::RefreshResults);
        let tab = if edit.manage_rights { self.tab } else { Section::Details };
        let body = match tab {
            Section::Details => html! {
                <Card>
                    <CardTitle>{edit.name.clone()}</CardTitle>
                    <CardBody>
                        <Flex space_items={[SpaceItems::Medium]}>
                            <FlexItem>
                                <label>{"Name des Albums "}
                                    <TextInput value={edit.name.clone()} onchange={text(|d, v| d.name = v)}/>
                                </label>
                            </FlexItem>
                            <FlexItem>
                                <label>{"Auto-Add (neue Dateien ab dieser Zeit) "}
                                    <TextInput r#type={TextInputType::DateTimeLocal} value={edit.autoadd.clone()}
                                        onchange={text(|d, v| d.autoadd = v)}/>
                                </label>
                            </FlexItem>
                            <FlexItem>
                                <label>{"FNCH Veranstaltungs-ID "}
                                    <TextInput value={edit.fnch.clone()} onchange={text(|d, v| d.fnch = v)}/>
                                </label>
                            </FlexItem>
                            <FlexItem>
                                <label>{"Timescoring (zum Beispiel FRA/HARAS.20250917.20250921) "}
                                    <TextInput value={edit.timescoring.clone()} onchange={text(|d, v| d.timescoring = v)}/>
                                </label>
                            </FlexItem>
                        </Flex>
                    </CardBody>
                </Card>
            },
            Section::Users => html! {
                <CheckList items={edit.all_users.clone()} selected={Rc::new(edit.users.clone())} on_toggle={toggle(|d| &mut d.users)}/>
            },
            Section::Groups => html! {
                <CheckList items={edit.all_groups.clone()} selected={Rc::new(edit.groups.clone())} on_toggle={toggle(|d| &mut d.groups)}/>
            },
        };
        let onselect = link.callback(AlbumManageMessage::Tab);
        html! {
            <AdminPage>
                // who sees the album is for the managers of the users; an editor sees only the details
                if edit.manage_rights {
                    <Tabs<Section> detached=true selected={self.tab} {onselect}>
                        <Tab<Section> index={Section::Details} title="Details"/>
                        <Tab<Section> index={Section::Users} title={format!("Nutzer ({})", edit.users.len())}/>
                        <Tab<Section> index={Section::Groups} title={format!("Gruppen ({})", edit.groups.len())}/>
                    </Tabs<Section>>
                }
                <crate::utils::unsaved::UnsavedGuard {changed}/>
                {body}
                {self.message.as_ref().map(notice)}
                <Flex space_items={[SpaceItems::Small]}>
                    <FlexItem><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={!changed} onclick={save} label="Speichern"/></FlexItem>
                    <FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={!changed} onclick={discard} label="Verwerfen"/></FlexItem>
                </Flex>
                {if has_source {
                    html! {
                        <Flex space_items={[SpaceItems::Small]}>
                            <FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={changed} onclick={refresh} label="Ergebnisse jetzt abrufen"/></FlexItem>
                        </Flex>
                    }
                } else {
                    html! {}
                }}
            </AdminPage>
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct ManageLinkProps {
    pub id: String,
}

/// The way from an album to its settings; only shown to administrators.
pub struct ManageLink {
    admin: bool,
    _context: AdminContext,
}

pub enum ManageLinkMessage {
    Admin(bool),
}

impl Component for ManageLink {
    type Message = ManageLinkMessage;
    type Properties = ManageLinkProps;

    fn create(ctx: &Context<Self>) -> Self {
        let context = AdminContext::new(ctx.link());
        if let Some(access) = context.access() {
            ctx.link().send_future(async move {
                match access
                    .graphql::<OverviewCurrentUser>(overview_current_user::Variables {})
                    .await
                {
                    // an editor looks after the album (title, labels, auto-add); the rights are a tab for managers
                    Ok(data) => {
                        ManageLinkMessage::Admin(data.current_user.is_some_and(|u| u.can_edit.unwrap_or(false)))
                    }
                    Err(_) => ManageLinkMessage::Admin(false),
                }
            });
        }
        Self {
            admin: false,
            _context: context,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        let ManageLinkMessage::Admin(admin) = msg;
        self.admin = admin;
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        if !self.admin {
            return html! {};
        }
        let to = AppRoute::Album {
            id: ctx.props().id.clone(),
            view: AlbumRoute::Manage,
        };
        html! {<Link<AppRoute> {to}>{"Verwalten"}</Link<AppRoute>>}
    }
}
