use crate::{
    components::{
        admin::{loading, notice, AdminContext, AdminNotice, AdminPage},
        check_list::CheckList,
        membership_list::{membership_updates, memberships, MembershipList},
    },
    data::{
        server_api::graphql::model::{
            admin_create_group, admin_list_albums, admin_list_groups, admin_list_users, admin_load_group,
            admin_remove_group, admin_update_credentials, admin_update_group, AdminCreateGroup, AdminListAlbums,
            AdminListGroups, AdminListUsers, AdminLoadGroup, AdminRemoveGroup, AdminUpdateCredentials,
            AdminUpdateGroup,
        },
        DataAccess, DataAccessError,
    },
    membership::Period,
    pages::app::routing::{AdminRoute, AppRoute},
};
use patternfly_yew::prelude::{
    Button, ButtonSize, ButtonType, ButtonVariant, Card, CardBody, Flex, FlexItem, Form, FormGroup, List, ListItem,
    ListType, SearchInput, SpaceItems, Tab, Tabs, TextInput,
};
use std::{
    collections::{BTreeMap, HashSet},
    rc::Rc,
};
use yew::{html, html_nested, Component, Context, Html, Properties, SubmitEvent};
use yew_nested_router::components::Link;

/// The label that carries the id of a group at the Swiss Equestrian federation (FNCH).
pub const FNCH_COMPETITOR_ID: &str = "fnch-competitor-id";
/// The label with the names of the drivers of a group at timescoring, separated by `;` (`BÜTIKOFER Vera; Yannik Scherrer`).
pub const TIMESCORING_NAME: &str = "timescoring-name";

/// The groups with a search field and a form to create one.
pub struct GroupList {
    context: AdminContext,
    /// number of the last load; an answer of an older load is dropped
    generation: u32,
    state: Option<Result<Vec<admin_list_groups::AdminListGroupsListGroups>, DataAccessError>>,
    search: String,
    message: Option<AdminNotice>,
    new_name: String,
}

pub enum GroupListMessage {
    Loaded(
        u32,
        Result<Vec<admin_list_groups::AdminListGroupsListGroups>, DataAccessError>,
    ),
    Search(String),
    NewName(String),
    Create,
    Created(Result<(), DataAccessError>),
}

impl GroupList {
    fn load(&mut self, ctx: &Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        if let Some(access) = self.context.access() {
            ctx.link().send_future(async move {
                let result = access
                    .graphql::<AdminListGroups>(admin_list_groups::Variables {})
                    .await
                    .map(|d| {
                        let mut groups = d.list_groups;
                        groups.sort_by_key(|g| g.name.to_lowercase());
                        groups
                    });
                GroupListMessage::Loaded(generation, result)
            });
        }
    }
}

impl Component for GroupList {
    type Message = GroupListMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let mut this = Self {
            context: AdminContext::new(ctx.link()),
            generation: 0,
            state: None,
            search: String::new(),
            message: None,
            new_name: String::new(),
        };
        this.load(ctx);
        this
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            GroupListMessage::Loaded(generation, result) => {
                if generation != self.generation {
                    return false;
                }
                self.state = Some(result);
            }
            GroupListMessage::Search(search) => self.search = search,
            GroupListMessage::NewName(name) => self.new_name = name,
            GroupListMessage::Create => {
                let name = self.new_name.trim().to_string();
                let Some(access) = self.context.access() else {
                    return false;
                };
                if name.is_empty() {
                    return false;
                }
                ctx.link().send_future(async move {
                    GroupListMessage::Created(
                        access
                            .graphql::<AdminCreateGroup>(admin_create_group::Variables { name })
                            .await
                            .map(|_| ()),
                    )
                });
                return false;
            }
            GroupListMessage::Created(Ok(())) => {
                self.new_name = String::new();
                self.load(ctx);
            }
            GroupListMessage::Created(Err(e)) => self.message = Some(AdminNotice::Failed(e)),
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let link = ctx.link();
        let (search, new_name) = (&self.search, &self.new_name);
        let onchange = link.callback(GroupListMessage::Search);
        let create = link.callback(|e: SubmitEvent| {
            e.prevent_default();
            GroupListMessage::Create
        });
        let groups = match &self.state {
            None => return loading("Lade Gruppen …"),
            Some(Err(error)) => return error.render_error_message(),
            Some(Ok(groups)) => groups,
        };
        let rows = groups.iter().filter(|g| search.is_empty() || g.name.to_lowercase().contains(search.to_lowercase().as_str())).map(|group| {
            let to = AppRoute::Admin { page: AdminRoute::Group { id: group.id.clone() } };
            let fnch = group.labels.iter().find(|l| l.label_name == FNCH_COMPETITOR_ID).map(|l| l.label_value.clone());
            html_nested! {
                <ListItem key={group.id.clone()}>
                    <Link<AppRoute> {to}>
                        <strong>{group.name.clone()}</strong><br/>
                        {{
                            let members = group.members.iter().map(|m| &m.user.id).collect::<HashSet<_>>().len();
                            let albums = group.can_access.len();
                            format!("{} {}, {} {}", members, if members == 1 { "Mitglied" } else { "Mitglieder" }, albums, if albums == 1 { "Album" } else { "Alben" })
                        }}
                        {fnch.map(|id| format!(", FNCH ID {id}"))}
                    </Link<AppRoute>>
                </ListItem>
            }
        });
        let oninput_name = link.callback(GroupListMessage::NewName);
        html! {
            <AdminPage>
                <Form onsubmit={create}>
                    <FormGroup label="Neue Gruppe">
                        <Flex space_items={[SpaceItems::Small]}>
                            <FlexItem><TextInput value={new_name.clone()} placeholder="Name" onchange={oninput_name}/></FlexItem>
                            <FlexItem><Button r#type={ButtonType::Submit} variant={ButtonVariant::Primary} size={ButtonSize::Small} label="Gruppe erstellen"/></FlexItem>
                        </Flex>
                    </FormGroup>
                </Form>
                {self.message.as_ref().map(notice)}
                <SearchInput aria_label="Gruppen suchen" placeholder="Gruppen suchen" value={search.clone()} {onchange}/>
                <List r#type={ListType::Bordered}>{for rows}</List>
            </AdminPage>
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct GroupData {
    id: String,
    name: String,
    fnch: String,
    timescoring: String,
    /// the time ranges per user, the users that are member
    users: BTreeMap<String, Vec<Period>>,
    albums: HashSet<Box<str>>,
    all_users: Rc<[(Box<str>, Box<str>)]>,
    all_albums: Rc<[(Box<str>, Box<str>)]>,
}

async fn load_group(access: &DataAccess, id: &str) -> Result<GroupData, DataAccessError> {
    let group = access
        .graphql::<AdminLoadGroup>(admin_load_group::Variables { id: id.to_string() })
        .await?
        .group_by_id
        .ok_or_else(|| DataAccessError::GroupNotFound(id.into()))?;
    let users = access
        .graphql::<AdminListUsers>(admin_list_users::Variables {})
        .await?
        .list_users;
    let albums = access
        .graphql::<AdminListAlbums>(admin_list_albums::Variables {})
        .await?
        .list_albums;
    let mut all_users: Vec<(Box<str>, Box<str>)> = users
        .into_iter()
        .map(|u| {
            let name = u
                .info
                .as_ref()
                .and_then(|i| i.name.clone())
                .unwrap_or_else(|| u.id.clone());
            (u.id.into(), name.into())
        })
        .collect();
    all_users.sort_by_key(|u| u.1.to_lowercase());
    let mut all_albums: Vec<(Box<str>, Box<str>)> = albums
        .into_iter()
        .filter(|a| a.album_time.is_some())
        .map(|a| {
            let name = a.name.clone().unwrap_or_else(|| a.id.clone());
            (a.id.into(), name.into())
        })
        .collect();
    all_albums.sort_by_key(|a| a.1.to_lowercase());
    Ok(GroupData {
        fnch: group
            .labels
            .iter()
            .find(|l| l.label_name == FNCH_COMPETITOR_ID)
            .map(|l| l.label_value.clone())
            .unwrap_or_default(),
        timescoring: group
            .labels
            .iter()
            .find(|l| l.label_name == TIMESCORING_NAME)
            .map(|l| l.label_value.clone())
            .unwrap_or_default(),
        users: memberships(group.members.iter().map(|m| {
            (
                m.user.id.clone(),
                Period::from_instants(
                    m.from.as_ref().map(|t| *t.as_ref()),
                    m.until.as_ref().map(|t| *t.as_ref()),
                ),
            )
        })),
        albums: group.can_access.iter().map(|a| a.id.as_str().into()).collect(),
        id: group.id,
        name: group.name,
        all_users: all_users.into(),
        all_albums: all_albums.into(),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Details,
    Users,
    Albums,
}

/// Writes the differences between the draft and the stored state.
async fn save(access: &DataAccess, before: &GroupData, edit: &GroupData) -> Result<(), DataAccessError> {
    let memberships = membership_updates(&before.users, &edit.users, |user| (user.to_string(), edit.id.clone()));
    let visibility: Vec<_> = edit
        .albums
        .symmetric_difference(&before.albums)
        .map(|album| admin_update_credentials::SingleGroupVisibilityUpdate {
            group_id: edit.id.clone(),
            album_id: album.to_string(),
            is_member: edit.albums.contains(album),
        })
        .collect();
    if !memberships.is_empty() || !visibility.is_empty() {
        access
            .graphql::<AdminUpdateCredentials>(admin_update_credentials::Variables {
                update: admin_update_credentials::CredentialUpgrade {
                    user_updates: Vec::new(),
                    group_updates: visibility,
                    group_membership_updates: memberships,
                },
            })
            .await?;
    }
    if edit.name != before.name || edit.fnch != before.fnch || edit.timescoring != before.timescoring {
        let mut new_labels = Vec::new();
        let mut remove_labels = Vec::new();
        for (name, now, was) in [
            (FNCH_COMPETITOR_ID, edit.fnch.trim(), before.fnch.trim()),
            (TIMESCORING_NAME, edit.timescoring.trim(), before.timescoring.trim()),
        ] {
            if now == was {
                continue;
            }
            if now.is_empty() {
                remove_labels.push(name.to_string());
            } else {
                new_labels.push(admin_update_group::LabelInput {
                    label_name: name.to_string(),
                    label_value: now.to_string(),
                });
            }
        }
        access
            .graphql::<AdminUpdateGroup>(admin_update_group::Variables {
                id: edit.id.clone(),
                update: admin_update_group::GroupUpdate {
                    new_name: Some(edit.name.clone()),
                    new_labels,
                    remove_labels,
                },
            })
            .await?;
    }
    Ok(())
}

#[derive(Properties, PartialEq)]
pub struct GroupEditProps {
    pub id: String,
}

/// One group: name, FNCH id, members and albums; saved with one button.
pub struct GroupEdit {
    context: AdminContext,
    /// number of the last load; an answer of an older load is dropped
    generation: u32,
    original: Option<Result<GroupData, DataAccessError>>,
    draft: Option<GroupData>,
    tab: Section,
    message: Option<AdminNotice>,
}

pub enum GroupEditMessage {
    Loaded(u32, Result<GroupData, DataAccessError>),
    /// a change of the draft
    Edit(Box<dyn FnOnce(&mut GroupData)>),
    Tab(Section),
    Save,
    Saved(Result<(), DataAccessError>),
    Discard,
    Delete,
    Deleted(Result<bool, DataAccessError>),
}

impl GroupEdit {
    fn load(&mut self, ctx: &Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        if let Some(access) = self.context.access() {
            let id = ctx.props().id.clone();
            ctx.link()
                .send_future(async move { GroupEditMessage::Loaded(generation, load_group(&access, &id).await) });
        }
    }
}

impl Component for GroupEdit {
    type Message = GroupEditMessage;
    type Properties = GroupEditProps;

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
            GroupEditMessage::Loaded(generation, result) => {
                if generation != self.generation {
                    return false;
                }
                self.draft = result.as_ref().ok().cloned();
                self.original = Some(result);
            }
            GroupEditMessage::Edit(apply) => {
                let Some(data) = &mut self.draft else {
                    return false;
                };
                apply(data);
            }
            GroupEditMessage::Tab(tab) => self.tab = tab,
            GroupEditMessage::Save => {
                let (Some(access), Some(Ok(before)), Some(edit)) = (self.context.access(), &self.original, &self.draft)
                else {
                    return false;
                };
                let (before, edit) = (before.clone(), edit.clone());
                ctx.link()
                    .send_future(async move { GroupEditMessage::Saved(save(&access, &before, &edit).await) });
                return false;
            }
            GroupEditMessage::Saved(result) => match result {
                Ok(()) => {
                    self.message = Some(AdminNotice::Saved);
                    self.load(ctx);
                }
                Err(e) => self.message = Some(AdminNotice::Failed(e)),
            },
            GroupEditMessage::Discard => {
                if let Some(Ok(before)) = &self.original {
                    self.draft = Some(before.clone());
                }
            }
            GroupEditMessage::Delete => {
                let (Some(access), Some(edit)) = (self.context.access(), &self.draft) else {
                    return false;
                };
                let confirmed = web_sys::window()
                    .and_then(|w| {
                        w.confirm_with_message(&format!(
                            "Die Gruppe „{}“ wirklich löschen? Sie wird auch bei allen Nutzern entfernt.",
                            edit.name
                        ))
                        .ok()
                    })
                    .unwrap_or(false);
                if !confirmed {
                    return false;
                }
                let id = edit.id.clone();
                ctx.link().send_future(async move {
                    GroupEditMessage::Deleted(
                        access
                            .graphql::<AdminRemoveGroup>(admin_remove_group::Variables { id })
                            .await
                            .map(|data| data.remove_group == Some(true)),
                    )
                });
                return false;
            }
            GroupEditMessage::Deleted(Ok(true)) => {
                self.context.navigate(AppRoute::Admin {
                    page: AdminRoute::Groups,
                });
                return false;
            }
            GroupEditMessage::Deleted(Ok(false)) => self.message = Some(AdminNotice::GroupNotDeleted),
            GroupEditMessage::Deleted(Err(e)) => self.message = Some(AdminNotice::Failed(e)),
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let (Some(Ok(before)), Some(edit)) = (&self.original, &self.draft) else {
            return match &self.original {
                Some(Err(error)) => error.render_error_message(),
                _ => loading("Lade Gruppe …"),
            };
        };
        let link = ctx.link();
        let toggle = |select: fn(&mut GroupData) -> &mut HashSet<Box<str>>| {
            link.callback(move |id: Box<str>| {
                GroupEditMessage::Edit(Box::new(move |data| {
                    let set = select(data);
                    if !set.remove(&id) {
                        set.insert(id);
                    }
                }))
            })
        };
        let text = |apply: fn(&mut GroupData, String)| {
            link.callback(move |value: String| GroupEditMessage::Edit(Box::new(move |data| apply(data, value))))
        };
        let changed = edit.name != before.name
            || edit.fnch != before.fnch
            || edit.timescoring != before.timescoring
            || !membership_updates(&before.users, &edit.users, |user| (user.to_string(), edit.id.clone())).is_empty()
            || edit.albums != before.albums;
        let save = link.callback(|_| GroupEditMessage::Save);
        let discard = link.callback(|_| GroupEditMessage::Discard);
        let delete = {
            let onclick = link.callback(|_| GroupEditMessage::Delete);
            html_nested! {<FlexItem><Button variant={ButtonVariant::Danger} size={ButtonSize::Small} {onclick} label="Gruppe löschen"/></FlexItem>}
        };
        let body = match self.tab {
            Section::Details => html! {
                <Card>
                    <CardBody>
                        <Form>
                            <FormGroup label="Name">
                                <TextInput value={edit.name.clone()} onchange={text(|d, v| d.name = v)}/>
                            </FormGroup>
                            <FormGroup label="FNCH Teilnehmer-ID">
                                <TextInput value={edit.fnch.clone()} onchange={text(|d, v| d.fnch = v)}/>
                            </FormGroup>
                            <FormGroup label="Namen bei Timescoring (mehrere mit Semikolon trennen)">
                                <TextInput value={edit.timescoring.clone()} onchange={text(|d, v| d.timescoring = v)}/>
                            </FormGroup>
                        </Form>
                    </CardBody>
                </Card>
            },
            Section::Users => {
                let on_change = link.callback(move |(user, periods): (String, Option<Vec<Period>>)| {
                    GroupEditMessage::Edit(Box::new(move |data| {
                        match periods {
                            Some(periods) => data.users.insert(user, periods),
                            None => data.users.remove(&user),
                        };
                    }))
                });
                html! {<MembershipList items={edit.all_users.clone()} memberships={Rc::new(edit.users.clone())} {on_change}/>}
            }
            Section::Albums => {
                html! {<CheckList items={edit.all_albums.clone()} selected={Rc::new(edit.albums.clone())} on_toggle={toggle(|d| &mut d.albums)}/>}
            }
        };
        let onselect = link.callback(GroupEditMessage::Tab);
        html! {
            <AdminPage>
                <Tabs<Section> detached=true selected={self.tab} {onselect}>
                    <Tab<Section> index={Section::Details} title="Details"/>
                    <Tab<Section> index={Section::Users} title={format!("Nutzer ({})", edit.users.len())}/>
                    <Tab<Section> index={Section::Albums} title={format!("Alben ({})", edit.albums.len())}/>
                </Tabs<Section>>
                <crate::utils::unsaved::UnsavedGuard {changed}/>
                {body}
                {self.message.as_ref().map(notice)}
                <Flex space_items={[SpaceItems::Small]}>
                    <FlexItem><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={!changed} onclick={save} label="Speichern"/></FlexItem>
                    <FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={!changed} onclick={discard} label="Verwerfen"/></FlexItem>
                    {for [delete]}
                </Flex>
            </AdminPage>
        }
    }
}
