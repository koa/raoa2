use crate::{
    components::{
        admin::{loading, notice, AdminContext, AdminNotice, AdminPage, PersonRow},
        check_list::CheckList,
        membership_list::{membership_updates, memberships, MembershipList},
    },
    data::{
        server_api::graphql::model::{
            admin_list_albums, admin_list_users, admin_load_user, admin_remove_user, admin_update_credentials,
            admin_update_user, AdminListAlbums, AdminListUsers, AdminLoadUser, AdminRemoveUser, AdminUpdateCredentials,
            AdminUpdateUser,
        },
        DataAccess, DataAccessError,
    },
    membership::Period,
    pages::app::routing::{AdminRoute, AppRoute},
};
use patternfly_yew::prelude::{
    Button, ButtonSize, ButtonVariant, Card, CardBody, CardTitle, Checkbox, CheckboxState, Flex, FlexItem, List,
    ListItem, ListType, SearchInput, SpaceItems, Tab, Tabs,
};
use std::{
    collections::{BTreeMap, HashSet},
    rc::Rc,
};
use yew::{html, html_nested, Component, Context, Html, Properties};
use yew_nested_router::components::Link;

/// The users with a search field; a click opens one.
pub struct UserList {
    _context: AdminContext,
    state: Option<Result<Vec<admin_list_users::AdminListUsersListUsers>, DataAccessError>>,
    search: String,
}

pub enum UserListMessage {
    Loaded(Result<Vec<admin_list_users::AdminListUsersListUsers>, DataAccessError>),
    Search(String),
}

impl Component for UserList {
    type Message = UserListMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let context = AdminContext::new(ctx.link());
        if let Some(access) = context.access() {
            ctx.link().send_future(async move {
                let result = access
                    .graphql::<AdminListUsers>(admin_list_users::Variables {})
                    .await
                    .map(|d| {
                        let mut users = d.list_users;
                        users.sort_by_key(|u| {
                            u.info
                                .as_ref()
                                .and_then(|i| i.name.clone())
                                .unwrap_or_default()
                                .to_lowercase()
                        });
                        users
                    });
                UserListMessage::Loaded(result)
            });
        }
        Self {
            _context: context,
            state: None,
            search: String::new(),
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            UserListMessage::Loaded(result) => self.state = Some(result),
            UserListMessage::Search(search) => self.search = search,
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let search = &self.search;
        let onchange = ctx.link().callback(UserListMessage::Search);
        let users = match &self.state {
            None => return loading("Lade Nutzer …"),
            Some(Err(error)) => return error.render_error_message(),
            Some(Ok(users)) => users,
        };
        let rows = users.iter().filter_map(|user| {
            let name = user
                .info
                .as_ref()
                .and_then(|i| i.name.clone())
                .unwrap_or_else(|| user.id.clone());
            let email = user.info.as_ref().and_then(|i| i.email.clone()).unwrap_or_default();
            let picture = user.info.as_ref().and_then(|i| i.picture.clone());
            if !search.is_empty()
                && !name.to_lowercase().contains(search.to_lowercase().as_str())
                && !email.to_lowercase().contains(search.to_lowercase().as_str())
            {
                return None;
            }
            let to = AppRoute::Admin {
                page: AdminRoute::User { id: user.id.clone() },
            };
            Some(html_nested! {
                <ListItem key={user.id.clone()}>
                    <Link<AppRoute> {to}><PersonRow {name} {email} {picture}/></Link<AppRoute>>
                </ListItem>
            })
        });
        html! {
            <AdminPage>
                <SearchInput aria_label="Nutzer suchen" placeholder="Nutzer suchen" value={search.clone()} {onchange}/>
                <List r#type={ListType::Bordered}>{for rows}</List>
            </AdminPage>
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct UserData {
    id: String,
    name: String,
    email: String,
    is_current: bool,
    can_manage_users: bool,
    is_editor: bool,
    /// the time ranges per group, the groups the user is member of
    groups: BTreeMap<String, Vec<Period>>,
    albums: HashSet<Box<str>>,
    all_groups: Rc<[(Box<str>, Box<str>)]>,
    all_albums: Rc<[(Box<str>, Box<str>)]>,
}

async fn load_user(access: &DataAccess, id: &str) -> Result<UserData, DataAccessError> {
    let data = access
        .graphql::<AdminLoadUser>(admin_load_user::Variables {
            user_id: id.to_string(),
        })
        .await?;
    let user = data
        .user_by_id
        .ok_or_else(|| DataAccessError::UserNotFound(id.into()))?;
    let albums = access
        .graphql::<AdminListAlbums>(admin_list_albums::Variables {})
        .await?
        .list_albums;
    let mut all_groups: Vec<(Box<str>, Box<str>)> = data
        .list_groups
        .into_iter()
        .map(|g| (g.id.into(), g.name.into()))
        .collect();
    all_groups.sort_by_key(|g| g.1.to_lowercase());
    let mut all_albums: Vec<(Box<str>, Box<str>)> = albums
        .into_iter()
        .filter(|a| a.album_time.is_some())
        .map(|a| {
            let name = a.name.clone().unwrap_or_else(|| a.id.clone());
            (a.id.into(), name.into())
        })
        .collect();
    all_albums.sort_by_key(|a| a.1.to_lowercase());
    Ok(UserData {
        is_current: data.current_user.as_ref().is_some_and(|c| c.id == user.id),
        can_manage_users: user.can_manage_users.unwrap_or(false),
        is_editor: user.is_editor.unwrap_or(false),
        name: user.info.as_ref().and_then(|i| i.name.clone()).unwrap_or_default(),
        email: user.info.as_ref().and_then(|i| i.email.clone()).unwrap_or_default(),
        groups: memberships(user.groups.unwrap_or_default().into_iter().flatten().map(|g| {
            (
                g.group.id,
                Period::from_instants(g.from.map(|t| *t.as_ref()), g.until.map(|t| *t.as_ref())),
            )
        })),
        albums: user
            .can_access_direct
            .unwrap_or_default()
            .into_iter()
            .flatten()
            .map(|a| a.id.into())
            .collect(),
        id: user.id,
        all_groups: all_groups.into(),
        all_albums: all_albums.into(),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Details,
    Groups,
    Albums,
}

/// Writes the differences between the draft and the stored state.
async fn save(access: &DataAccess, before: &UserData, edit: &UserData) -> Result<(), DataAccessError> {
    let user_id = edit.id.clone();
    let user_updates: Vec<_> = edit
        .albums
        .symmetric_difference(&before.albums)
        .map(|album| admin_update_credentials::SingleUserVisibilityUpdate {
            user_id: user_id.clone(),
            album_id: album.to_string(),
            is_member: edit.albums.contains(album),
        })
        .collect();
    let memberships = membership_updates(&before.groups, &edit.groups, |group| {
        (user_id.clone(), group.to_string())
    });
    if !user_updates.is_empty() || !memberships.is_empty() {
        access
            .graphql::<AdminUpdateCredentials>(admin_update_credentials::Variables {
                update: admin_update_credentials::CredentialUpgrade {
                    user_updates,
                    group_updates: Vec::new(),
                    group_membership_updates: memberships,
                },
            })
            .await?;
    }
    if edit.can_manage_users != before.can_manage_users || edit.is_editor != before.is_editor {
        access
            .graphql::<AdminUpdateUser>(admin_update_user::Variables {
                user_id: user_id.clone(),
                update: admin_update_user::UserUpdate {
                    visibility_updates: Vec::new(),
                    can_manage_users: Some(edit.can_manage_users),
                    is_editor: Some(edit.is_editor),
                    remove_temporary_passwords: None,
                },
            })
            .await?;
    }
    Ok(())
}

#[derive(Properties, PartialEq)]
pub struct UserEditProps {
    pub id: String,
}

/// One user: administrator and editor flags, groups and albums; saved with one button.
pub struct UserEdit {
    context: AdminContext,
    /// number of the last load; an answer of an older load is dropped
    generation: u32,
    original: Option<Result<UserData, DataAccessError>>,
    /// the edited state
    draft: Option<UserData>,
    tab: Section,
    message: Option<AdminNotice>,
}

pub enum UserEditMessage {
    Loaded(u32, Result<UserData, DataAccessError>),
    /// a change of the draft
    Edit(Box<dyn FnOnce(&mut UserData)>),
    Tab(Section),
    Save,
    Saved(Result<(), DataAccessError>),
    Discard,
    Delete,
    Deleted(Result<(), DataAccessError>),
}

impl UserEdit {
    fn load(&mut self, ctx: &Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        if let Some(access) = self.context.access() {
            let id = ctx.props().id.clone();
            ctx.link()
                .send_future(async move { UserEditMessage::Loaded(generation, load_user(&access, &id).await) });
        }
    }
}

impl Component for UserEdit {
    type Message = UserEditMessage;
    type Properties = UserEditProps;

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
            UserEditMessage::Loaded(generation, result) => {
                if generation != self.generation {
                    return false;
                }
                self.draft = result.as_ref().ok().cloned();
                self.original = Some(result);
            }
            UserEditMessage::Edit(apply) => {
                let Some(data) = &mut self.draft else {
                    return false;
                };
                apply(data);
            }
            UserEditMessage::Tab(tab) => self.tab = tab,
            UserEditMessage::Save => {
                let (Some(access), Some(Ok(before)), Some(edit)) = (self.context.access(), &self.original, &self.draft)
                else {
                    return false;
                };
                let (before, edit) = (before.clone(), edit.clone());
                ctx.link()
                    .send_future(async move { UserEditMessage::Saved(save(&access, &before, &edit).await) });
                return false;
            }
            UserEditMessage::Saved(result) => match result {
                Ok(()) => {
                    self.message = Some(AdminNotice::Saved);
                    self.load(ctx);
                }
                Err(e) => self.message = Some(AdminNotice::Failed(e)),
            },
            UserEditMessage::Discard => {
                if let Some(Ok(before)) = &self.original {
                    self.draft = Some(before.clone());
                }
            }
            UserEditMessage::Delete => {
                let (Some(access), Some(edit)) = (self.context.access(), &self.draft) else {
                    return false;
                };
                let confirmed = web_sys::window()
                    .and_then(|w| w.confirm_with_message("Diesen Nutzer wirklich löschen?").ok())
                    .unwrap_or(false);
                if !confirmed {
                    return false;
                }
                let id = edit.id.clone();
                ctx.link().send_future(async move {
                    UserEditMessage::Deleted(
                        access
                            .graphql::<AdminRemoveUser>(admin_remove_user::Variables { id })
                            .await
                            .map(|_| ()),
                    )
                });
                return false;
            }
            UserEditMessage::Deleted(Ok(())) => {
                self.context.navigate(AppRoute::Admin {
                    page: AdminRoute::Users,
                });
                return false;
            }
            UserEditMessage::Deleted(Err(e)) => self.message = Some(AdminNotice::Failed(e)),
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let (Some(Ok(before)), Some(edit)) = (&self.original, &self.draft) else {
            return match &self.original {
                Some(Err(error)) => error.render_error_message(),
                _ => loading("Lade Nutzer …"),
            };
        };
        let link = ctx.link();
        let toggle = |select: fn(&mut UserData) -> &mut HashSet<Box<str>>| {
            link.callback(move |id: Box<str>| {
                UserEditMessage::Edit(Box::new(move |data| {
                    let set = select(data);
                    if !set.remove(&id) {
                        set.insert(id);
                    }
                }))
            })
        };
        let set_flag = |apply: fn(&mut UserData, bool)| {
            link.callback(move |state: CheckboxState| {
                let checked: bool = state.into();
                UserEditMessage::Edit(Box::new(move |data| apply(data, checked)))
            })
        };

        let changed = !membership_updates(&before.groups, &edit.groups, |group| {
            (edit.id.clone(), group.to_string())
        })
        .is_empty()
            || edit.albums != before.albums
            || edit.can_manage_users != before.can_manage_users
            || edit.is_editor != before.is_editor;
        let save = link.callback(|_| UserEditMessage::Save);
        let discard = link.callback(|_| UserEditMessage::Discard);
        let delete = (!edit.is_current).then(|| {
            let onclick = link.callback(|_| UserEditMessage::Delete);
            html_nested! {<FlexItem><Button variant={ButtonVariant::Danger} size={ButtonSize::Small} {onclick} label="Nutzer löschen"/></FlexItem>}
        });

        let body = match self.tab {
            Section::Details => html! {
                <Card>
                    <CardTitle>{edit.name.clone()}</CardTitle>
                    <CardBody>
                        <div>{edit.email.clone()}</div>
                        <Checkbox checked={edit.can_manage_users} onchange={set_flag(|d, v| d.can_manage_users = v)} label="Administrator"/>
                        <Checkbox checked={edit.is_editor} onchange={set_flag(|d, v| d.is_editor = v)} label="Editor"/>
                    </CardBody>
                </Card>
            },
            Section::Groups => {
                let on_change = link.callback(move |(group, periods): (String, Option<Vec<Period>>)| {
                    UserEditMessage::Edit(Box::new(move |data| {
                        match periods {
                            Some(periods) => data.groups.insert(group, periods),
                            None => data.groups.remove(&group),
                        };
                    }))
                });
                html! {<MembershipList items={edit.all_groups.clone()} memberships={Rc::new(edit.groups.clone())} {on_change}/>}
            }
            Section::Albums => {
                html! {<CheckList items={edit.all_albums.clone()} selected={Rc::new(edit.albums.clone())} on_toggle={toggle(|d| &mut d.albums)}/>}
            }
        };
        let onselect = link.callback(UserEditMessage::Tab);
        html! {
            <AdminPage>
                <Tabs<Section> detached=true selected={self.tab} {onselect}>
                    <Tab<Section> index={Section::Details} title="Details"/>
                    <Tab<Section> index={Section::Groups} title={format!("Gruppen ({})", edit.groups.len())}/>
                    <Tab<Section> index={Section::Albums} title={format!("Alben ({})", edit.albums.len())}/>
                </Tabs<Section>>
                <crate::utils::unsaved::UnsavedGuard {changed}/>
                {body}
                {self.message.as_ref().map(notice)}
                <Flex space_items={[SpaceItems::Small]}>
                    <FlexItem><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={!changed} onclick={save} label="Speichern"/></FlexItem>
                    <FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={!changed} onclick={discard} label="Verwerfen"/></FlexItem>
                    {for delete}
                </Flex>
            </AdminPage>
        }
    }
}
