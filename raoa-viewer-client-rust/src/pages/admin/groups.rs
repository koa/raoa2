use crate::{
    membership::Period,
    components::{
        admin::{loading, notice, AdminNotice, AdminPage},
        check_list::CheckList,
        membership_list::{memberships, membership_updates, MembershipList},
    },
    data::{
        server_api::graphql::model::{
            admin_create_group, admin_list_albums, admin_list_groups, admin_list_users, admin_load_group,
            admin_remove_group, admin_update_credentials, admin_update_group, AdminCreateGroup, AdminListAlbums, AdminListGroups,
            AdminListUsers, AdminLoadGroup, AdminRemoveGroup, AdminUpdateCredentials, AdminUpdateGroup,
        },
        DataAccess, DataAccessError,
    },
    pages::app::routing::{AdminRoute, AppRoute},
};
use std::{collections::{BTreeMap, HashSet}, rc::Rc};
use patternfly_yew::prelude::{
    Button, ButtonSize, ButtonType, ButtonVariant, Card, CardBody, Flex, FlexItem, Form, FormGroup, List, ListItem,
    ListType, SearchInput, SpaceItems, Tab, Tabs, TextInput,
};
use yew::{
    function_component, html, html_nested, platform::spawn_local, use_context, use_effect_with, use_state, Callback,
    Html, Properties, SubmitEvent,
};
use yew_nested_router::{components::Link, prelude::use_router};

/// The label that carries the id of a group at the Swiss Equestrian federation (FNCH).
pub const FNCH_COMPETITOR_ID: &str = "fnch-competitor-id";
/// The label with the names of the drivers of a group at timescoring, separated by `;` (`BÜTIKOFER Vera; Yannik Scherrer`).
pub const TIMESCORING_NAME: &str = "timescoring-name";

/// The groups with a search field and a form to create one.
#[function_component]
pub fn GroupList() -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| None::<Result<Vec<admin_list_groups::AdminListGroupsListGroups>, DataAccessError>>);
    let search = use_state(String::new);
    let reload = use_state(|| 0u32);
    let message = use_state(|| None::<AdminNotice>);
    let new_name = use_state(String::new);
    {
        let (access, state) = (access.clone(), state.clone());
        use_effect_with((*reload, access.is_some()), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    let result = access
                        .graphql::<AdminListGroups>(admin_list_groups::Variables {})
                        .await
                        .map(|d| {
                            let mut groups = d.list_groups;
                            groups.sort_by_key(|g| g.name.to_lowercase());
                            groups
                        });
                    state.set(Some(result));
                });
            }
        });
    }
    let onchange = {
        let search = search.clone();
        Callback::from(move |value: String| search.set(value))
    };
    let create = {
        let (access, reload, message, new_name) = (access.clone(), reload.clone(), message.clone(), new_name.clone());
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let name = new_name.trim().to_string();
            let Some(access) = access.clone() else { return };
            if name.is_empty() {
                return;
            }
            let (reload, message, new_name) = (reload.clone(), message.clone(), new_name.clone());
            spawn_local(async move {
                match access.graphql::<AdminCreateGroup>(admin_create_group::Variables { name }).await {
                    Ok(_) => {
                        new_name.set(String::new());
                        reload.set(*reload + 1);
                    }
                    Err(e) => message.set(Some(AdminNotice::Failed(e))),
                }
            });
        })
    };
    let groups = match &*state {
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
    let oninput_name = {
        let new_name = new_name.clone();
        Callback::from(move |value: String| new_name.set(value))
    };
    html! {
        <AdminPage>
            <Form onsubmit={create}>
                <FormGroup label="Neue Gruppe">
                    <Flex space_items={[SpaceItems::Small]}>
                        <FlexItem><TextInput value={(*new_name).clone()} placeholder="Name" onchange={oninput_name}/></FlexItem>
                        <FlexItem><Button r#type={ButtonType::Submit} variant={ButtonVariant::Primary} size={ButtonSize::Small} label="Gruppe erstellen"/></FlexItem>
                    </Flex>
                </FormGroup>
            </Form>
            {(*message).as_ref().map(notice)}
            <SearchInput aria_label="Gruppen suchen" placeholder="Gruppen suchen" value={(*search).clone()} {onchange}/>
            <List r#type={ListType::Bordered}>{for rows}</List>
        </AdminPage>
    }
}

#[derive(Clone, PartialEq)]
struct GroupData {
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
    let users = access.graphql::<AdminListUsers>(admin_list_users::Variables {}).await?.list_users;
    let albums = access.graphql::<AdminListAlbums>(admin_list_albums::Variables {}).await?.list_albums;
    let mut all_users: Vec<(Box<str>, Box<str>)> = users
        .into_iter()
        .map(|u| {
            let name = u.info.as_ref().and_then(|i| i.name.clone()).unwrap_or_else(|| u.id.clone());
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
            (m.user.id.clone(), Period::from_instants(m.from.as_ref().map(|t| *t.as_ref()), m.until.as_ref().map(|t| *t.as_ref())))
        })),
        albums: group.can_access.iter().map(|a| a.id.as_str().into()).collect(),
        id: group.id,
        name: group.name,
        all_users: all_users.into(),
        all_albums: all_albums.into(),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Details,
    Users,
    Albums,
}

#[derive(Properties, PartialEq)]
pub struct GroupEditProps {
    pub id: String,
}

/// One group: name, FNCH id, members and albums; saved with one button.
#[function_component]
pub fn GroupEdit(props: &GroupEditProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let router = use_router::<AppRoute>();
    let reload = use_state(|| 0u32);
    let original = use_state(|| None::<Result<GroupData, DataAccessError>>);
    let draft = use_state(|| None::<GroupData>);
    let tab = use_state(|| Section::Details);
    let message = use_state(|| None::<AdminNotice>);
    {
        let (access, original, draft, id) = (access.clone(), original.clone(), draft.clone(), props.id.clone());
        use_effect_with((*reload, props.id.clone(), access.is_some()), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    let result = load_group(&access, &id).await;
                    draft.set(result.as_ref().ok().cloned());
                    original.set(Some(result));
                });
            }
        });
    }
    let (Some(access), Some(Ok(before)), Some(edit)) = (access, (*original).clone(), (*draft).clone()) else {
        return match &*original {
            Some(Err(error)) => error.render_error_message(),
            _ => loading("Lade Gruppe …"),
        };
    };
    let toggle = |select: fn(&mut GroupData) -> &mut HashSet<Box<str>>| {
        let draft = draft.clone();
        Callback::from(move |id: Box<str>| {
            if let Some(mut data) = (*draft).clone() {
                let set = select(&mut data);
                if !set.remove(&id) {
                    set.insert(id);
                }
                draft.set(Some(data));
            }
        })
    };
    let text = |apply: fn(&mut GroupData, String)| {
        let draft = draft.clone();
        Callback::from(move |value: String| {
            if let Some(mut data) = (*draft).clone() {
                apply(&mut data, value);
                draft.set(Some(data));
            }
        })
    };
    let changed = edit.name != before.name
        || edit.fnch != before.fnch
        || edit.timescoring != before.timescoring
        || !membership_updates(&before.users, &edit.users, |user| (user.to_string(), edit.id.clone())).is_empty()
        || edit.albums != before.albums;
    let save = {
        let (access, message, reload, before, edit) = (access.clone(), message.clone(), reload.clone(), before.clone(), edit.clone());
        Callback::from(move |_| {
            let (access, message, reload, before, edit) = (access.clone(), message.clone(), reload.clone(), before.clone(), edit.clone());
            spawn_local(async move {
                let result: Result<(), DataAccessError> = async {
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
                .await;
                match result {
                    Ok(()) => {
                        message.set(Some(AdminNotice::Saved));
                        reload.set(*reload + 1);
                    }
                    Err(e) => message.set(Some(AdminNotice::Failed(e))),
                }
            });
        })
    };
    let discard = {
        let (draft, before) = (draft.clone(), before.clone());
        Callback::from(move |_| draft.set(Some(before.clone())))
    };
    let delete = {
        let (access, message, router, id, name) =
            (access.clone(), message.clone(), router.clone(), edit.id.clone(), edit.name.clone());
        let onclick = Callback::from(move |_| {
            let confirmed = web_sys::window()
                .and_then(|w| {
                    w.confirm_with_message(&format!("Die Gruppe „{name}“ wirklich löschen? Sie wird auch bei allen Nutzern entfernt."))
                        .ok()
                })
                .unwrap_or(false);
            if !confirmed {
                return;
            }
            let (access, message, router, id) = (access.clone(), message.clone(), router.clone(), id.clone());
            spawn_local(async move {
                match access.graphql::<AdminRemoveGroup>(admin_remove_group::Variables { id }).await {
                    Ok(data) if data.remove_group == Some(true) => {
                        if let Some(router) = router {
                            router.push(AppRoute::Admin { page: AdminRoute::Groups });
                        }
                    }
                    Ok(_) => message.set(Some(AdminNotice::GroupNotDeleted)),
                    Err(e) => message.set(Some(AdminNotice::Failed(e))),
                }
            });
        });
        html_nested! {<FlexItem><Button variant={ButtonVariant::Danger} size={ButtonSize::Small} {onclick} label="Gruppe löschen"/></FlexItem>}
    };
    let body = match *tab {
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
            let on_change = {
                let draft = draft.clone();
                Callback::from(move |(user, periods): (String, Option<Vec<Period>>)| {
                    if let Some(mut data) = (*draft).clone() {
                        match periods {
                            Some(periods) => data.users.insert(user, periods),
                            None => data.users.remove(&user),
                        };
                        draft.set(Some(data));
                    }
                })
            };
            html! {<MembershipList items={edit.all_users.clone()} memberships={Rc::new(edit.users.clone())} {on_change}/>}
        }
        Section::Albums => html! {<CheckList items={edit.all_albums.clone()} selected={Rc::new(edit.albums.clone())} on_toggle={toggle(|d| &mut d.albums)}/>},
    };
    let onselect = {
        let tab = tab.clone();
        Callback::from(move |value: Section| tab.set(value))
    };
    html! {
        <AdminPage>
            <Tabs<Section> detached=true selected={*tab} {onselect}>
                <Tab<Section> index={Section::Details} title="Details"/>
                <Tab<Section> index={Section::Users} title={format!("Nutzer ({})", edit.users.len())}/>
                <Tab<Section> index={Section::Albums} title={format!("Alben ({})", edit.albums.len())}/>
            </Tabs<Section>>
            <crate::utils::unsaved::UnsavedGuard {changed}/>
            {body}
            {(*message).as_ref().map(notice)}
            <Flex space_items={[SpaceItems::Small]}>
                <FlexItem><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={!changed} onclick={save} label="Speichern"/></FlexItem>
                <FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={!changed} onclick={discard} label="Verwerfen"/></FlexItem>
                {for [delete]}
            </Flex>
        </AdminPage>
    }
}
