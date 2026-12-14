use crate::{
    components::{check_list::CheckList, membership_list::MembershipList},
    membership::{normalize, Period},
    data::{
        server_api::graphql::model::{
            admin_list_albums, admin_list_users, admin_load_user, admin_remove_user, admin_update_credentials,
            admin_update_user, AdminListAlbums, AdminListUsers, AdminLoadUser, AdminRemoveUser,
            AdminUpdateCredentials, AdminUpdateUser,
        },
        DataAccess, DataAccessError,
    },
    pages::app::routing::{AdminRoute, AppRoute},
};
use std::{
    collections::{BTreeMap, HashSet},
    rc::Rc,
};
use web_sys::HtmlInputElement;
use yew::{
    function_component, html, platform::spawn_local, use_context, use_effect_with, use_state, Callback, Html,
    InputEvent, Properties, TargetCast,
};
use yew_nested_router::{components::Link, prelude::use_router};

/// The users with a search field; a click opens one.
#[function_component]
pub fn UserList() -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| None::<Result<Vec<admin_list_users::AdminListUsersListUsers>, DataAccessError>>);
    let search = use_state(String::new);
    {
        let (access, state) = (access.clone(), state.clone());
        use_effect_with(access.is_some(), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    let result = access
                        .graphql::<AdminListUsers>(admin_list_users::Variables {})
                        .await
                        .map(|d| {
                            let mut users = d.list_users;
                            users.sort_by_key(|u| {
                                u.info.as_ref().and_then(|i| i.name.clone()).unwrap_or_default().to_lowercase()
                            });
                            users
                        });
                    state.set(Some(result));
                });
            }
        });
    }
    let oninput = {
        let search = search.clone();
        Callback::from(move |e: InputEvent| search.set(e.target_unchecked_into::<HtmlInputElement>().value().to_lowercase()))
    };
    let users = match &*state {
        None => return html! {<p class="admin-empty">{"Lade Nutzer …"}</p>},
        Some(Err(error)) => return error.render_error_message(),
        Some(Ok(users)) => users,
    };
    let rows = users.iter().filter_map(|user| {
        let name = user.info.as_ref().and_then(|i| i.name.clone()).unwrap_or_else(|| user.id.clone());
        let email = user.info.as_ref().and_then(|i| i.email.clone()).unwrap_or_default();
        let picture = user.info.as_ref().and_then(|i| i.picture.clone());
        if !search.is_empty() && !name.to_lowercase().contains(search.as_str()) && !email.to_lowercase().contains(search.as_str()) {
            return None;
        }
        let to = AppRoute::Admin { page: AdminRoute::User { id: user.id.clone() } };
        Some(html! {
            <li key={user.id.clone()}>
                <Link<AppRoute> {to}>
                    <span class="admin-person">
                        {picture.map(|src| html!{<img class="admin-avatar" {src} alt="" referrerpolicy="no-referrer"/>})}
                        <span><strong>{name}</strong><br/>{email}</span>
                    </span>
                </Link<AppRoute>>
            </li>
        })
    });
    html! {
        <div class="admin-page">
            <input type="search" placeholder="Nutzer suchen" {oninput} aria-label="Nutzer suchen"/>
            <ul class="admin-list">{for rows}</ul>
        </div>
    }
}

#[derive(Clone, PartialEq)]
struct UserData {
    id: String,
    name: String,
    email: String,
    is_current: bool,
    can_manage_users: bool,
    is_editor: bool,
    /// the time ranges per group, the groups the user is member of
    groups: BTreeMap<String, Vec<Period>>,
    albums: HashSet<String>,
    all_groups: Rc<Vec<(String, String)>>,
    all_albums: Rc<Vec<(String, String)>>,
}

async fn load_user(access: &DataAccess, id: &str) -> Result<UserData, DataAccessError> {
    let data = access
        .graphql::<AdminLoadUser>(admin_load_user::Variables { user_id: id.to_string() })
        .await?;
    let user = data
        .user_by_id
        .ok_or_else(|| DataAccessError::Server(format!("Nutzer {id} nicht gefunden")))?;
    let albums = access
        .graphql::<AdminListAlbums>(admin_list_albums::Variables {})
        .await?
        .list_albums;
    let mut all_groups: Vec<(String, String)> = data.list_groups.into_iter().map(|g| (g.id, g.name)).collect();
    all_groups.sort_by_key(|g| g.1.to_lowercase());
    let mut all_albums: Vec<(String, String)> = albums
        .into_iter()
        .filter(|a| a.album_time.is_some())
        .map(|a| {
            let name = a.name.clone().unwrap_or_else(|| a.id.clone());
            (a.id, name)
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
            (g.group.id, Period::from_instants(g.from.map(|t| *t.as_ref()), g.until.map(|t| *t.as_ref())))
        })),
        albums: user.can_access_direct.unwrap_or_default().into_iter().flatten().map(|a| a.id).collect(),
        id: user.id,
        all_groups: Rc::new(all_groups),
        all_albums: Rc::new(all_albums),
    })
}

/// The ranges of the memberships per group, separate ranges of one group together.
fn memberships(found: impl Iterator<Item = (String, Period)>) -> BTreeMap<String, Vec<Period>> {
    let mut result: BTreeMap<String, Vec<Period>> = BTreeMap::new();
    for (group, period) in found {
        result.entry(group).or_default().push(period);
    }
    result.values_mut().for_each(|periods| *periods = normalize(periods));
    result
}

/// The changes of the memberships as updates of the server. A group with changed ranges is removed completely
/// and added again with the new ranges.
fn membership_updates(
    user_id: &str,
    before: &BTreeMap<String, Vec<Period>>,
    after: &BTreeMap<String, Vec<Period>>,
) -> Vec<admin_update_credentials::SingleGroupMembershipUpdate> {
    let mut updates = Vec::new();
    let groups: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for group in groups {
        let old = before.get(group).map(|p| normalize(p)).unwrap_or_default();
        let new = after.get(group).map(|p| normalize(p)).unwrap_or_default();
        if old == new {
            continue;
        }
        let update = |from, until, is_member| admin_update_credentials::SingleGroupMembershipUpdate {
            user_id: user_id.to_string(),
            group_id: group.clone(),
            from,
            until,
            is_member,
        };
        if !old.is_empty() {
            updates.push(update(None, None, false));
        }
        for period in new {
            let (from, until) = period.to_instants();
            updates.push(update(from.map(Into::into), until.map(Into::into), true));
        }
    }
    updates
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Details,
    Groups,
    Albums,
}

#[derive(Properties, PartialEq)]
pub struct UserEditProps {
    pub id: String,
}

/// One user: administrator and editor flags, groups and albums; saved with one button.
#[function_component]
pub fn UserEdit(props: &UserEditProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let router = use_router::<AppRoute>();
    let reload = use_state(|| 0u32);
    let original = use_state(|| None::<Result<UserData, DataAccessError>>);
    // the edited state
    let draft = use_state(|| None::<UserData>);
    let tab = use_state(|| Tab::Details);
    let message = use_state(|| None::<String>);
    {
        let (access, original, draft, id) = (access.clone(), original.clone(), draft.clone(), props.id.clone());
        use_effect_with((*reload, props.id.clone(), access.is_some()), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    let result = load_user(&access, &id).await;
                    draft.set(result.as_ref().ok().cloned());
                    original.set(Some(result));
                });
            }
        });
    }
    let (Some(access), Some(Ok(before)), Some(edit)) = (access, (*original).clone(), (*draft).clone()) else {
        return match &*original {
            Some(Err(error)) => error.render_error_message(),
            _ => html! {<p class="admin-empty">{"Lade Nutzer …"}</p>},
        };
    };

    let toggle = |select: fn(&mut UserData) -> &mut HashSet<String>| {
        let draft = draft.clone();
        Callback::from(move |id: String| {
            if let Some(mut data) = (*draft).clone() {
                let set = select(&mut data);
                if !set.remove(&id) {
                    set.insert(id);
                }
                draft.set(Some(data));
            }
        })
    };
    let set_flag = |apply: fn(&mut UserData, bool)| {
        let draft = draft.clone();
        Callback::from(move |e: yew::Event| {
            let checked = e.target_unchecked_into::<HtmlInputElement>().checked();
            if let Some(mut data) = (*draft).clone() {
                apply(&mut data, checked);
                draft.set(Some(data));
            }
        })
    };

    let changed = membership_updates(&edit.id, &before.groups, &edit.groups).len() > 0
        || edit.albums != before.albums
        || edit.can_manage_users != before.can_manage_users
        || edit.is_editor != before.is_editor;
    let save = {
        let (access, message, reload, before, edit) = (access.clone(), message.clone(), reload.clone(), before.clone(), edit.clone());
        Callback::from(move |_| {
            let (access, message, reload, before, edit) = (access.clone(), message.clone(), reload.clone(), before.clone(), edit.clone());
            spawn_local(async move {
                let result: Result<(), DataAccessError> = async {
                    let user_id = edit.id.clone();
                    let user_updates: Vec<_> = edit
                        .albums
                        .symmetric_difference(&before.albums)
                        .map(|album| admin_update_credentials::SingleUserVisibilityUpdate {
                            user_id: user_id.clone(),
                            album_id: album.clone(),
                            is_member: edit.albums.contains(album),
                        })
                        .collect();
                    let memberships = membership_updates(&user_id, &before.groups, &edit.groups);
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
                .await;
                match result {
                    Ok(()) => {
                        message.set(Some("Gespeichert".into()));
                        reload.set(*reload + 1);
                    }
                    Err(e) => message.set(Some(e.to_string())),
                }
            });
        })
    };
    let discard = {
        let (draft, before) = (draft.clone(), before.clone());
        Callback::from(move |_| draft.set(Some(before.clone())))
    };
    let delete = (!edit.is_current).then(|| {
        let (access, message, router, id) = (access.clone(), message.clone(), router.clone(), edit.id.clone());
        let onclick = Callback::from(move |_| {
            let confirmed = web_sys::window()
                .and_then(|w| w.confirm_with_message("Diesen Nutzer wirklich löschen?").ok())
                .unwrap_or(false);
            if !confirmed {
                return;
            }
            let (access, message, router, id) = (access.clone(), message.clone(), router.clone(), id.clone());
            spawn_local(async move {
                match access.graphql::<AdminRemoveUser>(admin_remove_user::Variables { id }).await {
                    Ok(_) => {
                        if let Some(router) = router {
                            router.push(AppRoute::Admin { page: AdminRoute::Users });
                        }
                    }
                    Err(e) => message.set(Some(e.to_string())),
                }
            });
        });
        html! {<button type="button" class="pf-v6-c-button pf-m-danger pf-m-small" {onclick}>{"Nutzer löschen"}</button>}
    });

    let tab_button = |label: &str, value: Tab| {
        let tab = tab.clone();
        let class = if *tab == value { "pf-v6-c-button pf-m-primary pf-m-small" } else { "pf-v6-c-button pf-m-secondary pf-m-small" };
        html! {<button type="button" {class} onclick={Callback::from(move |_| tab.set(value))}>{label.to_string()}</button>}
    };
    let body = match *tab {
        Tab::Details => html! {
            <div class="admin-card">
                <strong>{edit.name.clone()}</strong>
                <div>{edit.email.clone()}</div>
                <label><input type="checkbox" checked={edit.can_manage_users} onchange={set_flag(|d, v| d.can_manage_users = v)}/>{" Administrator"}</label>
                <label><input type="checkbox" checked={edit.is_editor} onchange={set_flag(|d, v| d.is_editor = v)}/>{" Editor"}</label>
            </div>
        },
        Tab::Groups => {
            let on_change = {
                let draft = draft.clone();
                Callback::from(move |(group, periods): (String, Option<Vec<Period>>)| {
                    if let Some(mut data) = (*draft).clone() {
                        match periods {
                            Some(periods) => data.groups.insert(group, periods),
                            None => data.groups.remove(&group),
                        };
                        draft.set(Some(data));
                    }
                })
            };
            html! {<MembershipList items={edit.all_groups.clone()} memberships={Rc::new(edit.groups.clone())} {on_change}/>}
        }
        Tab::Albums => html! {<CheckList items={edit.all_albums.clone()} selected={Rc::new(edit.albums.clone())} on_toggle={toggle(|d| &mut d.albums)}/>},
    };
    html! {
        <div class="admin-page">
            <div class="filter-group">
                {tab_button("Details", Tab::Details)}
                {tab_button(&format!("Gruppen ({})", edit.groups.len()), Tab::Groups)}
                {tab_button(&format!("Alben ({})", edit.albums.len()), Tab::Albums)}
            </div>
            {body}
            {(*message).clone().map(|text| html!{<div class="admin-message" role="status">{text}</div>})}
            <div class="filter-group">
                <button type="button" class="pf-v6-c-button pf-m-primary pf-m-small" disabled={!changed} onclick={save}>{"Speichern"}</button>
                <button type="button" class="pf-v6-c-button pf-m-secondary pf-m-small" disabled={!changed} onclick={discard}>{"Verwerfen"}</button>
                {delete}
            </div>
        </div>
    }
}
