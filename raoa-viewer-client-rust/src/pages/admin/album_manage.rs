use crate::{
    components::{
        admin::{loading, notice, AdminNotice, AdminPage},
        check_list::CheckList,
    },
    data::{
        server_api::graphql::model::{
            admin_update_credentials, album_manage_update, album_settings, AdminUpdateCredentials, AlbumManageUpdate,
            AlbumSettings, OverviewCurrentUser, overview_current_user,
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
use yew_nested_router::components::Link;
use yew::{
    function_component, html, platform::spawn_local, use_context, use_effect_with, use_state, Callback, Html,
    Properties,
};

/// Name of the label with the id of the competition of Swiss Equestrian.
const FNCH_COMPETITION_ID: &str = "fnch-competition-id";
/// Name of the label with the event at timescoring (`FRA/HARAS.20250917.20250921`).
pub const TIMESCORING_EVENT: &str = "timescoring-event";
/// The format of an `<input type="datetime-local">`.
pub(crate) const INPUT_FORMAT: &str = "%Y-%m-%dT%H:%M";

#[derive(Clone, PartialEq)]
struct AlbumData {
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
        .graphql::<AlbumSettings>(album_settings::Variables { album_id: id.to_string() })
        .await?;
    let album = data
        .album_by_id
        .ok_or_else(|| DataAccessError::AlbumNotFound(id.into()))?;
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
    let mut all_groups: Vec<(Box<str>, Box<str>)> =
        data.list_groups.into_iter().map(|g| (g.id.into(), g.name.into())).collect();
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
        autoadd: album.autoadd_dates.first().map(|t| to_input(*t.as_ref())).unwrap_or_default(),
        all_users: all_users.into(),
        all_groups: all_groups.into(),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Details,
    Users,
    Groups,
}

#[derive(Properties, PartialEq)]
pub struct AlbumManageProps {
    pub id: String,
}

/// The settings of one album: auto-add time, competition id and who may see it.
#[function_component]
pub fn AlbumManage(props: &AlbumManageProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let reload = use_state(|| 0u32);
    let original = use_state(|| None::<Result<AlbumData, DataAccessError>>);
    let draft = use_state(|| None::<AlbumData>);
    let tab = use_state(|| Section::Details);
    let message = use_state(|| None::<AdminNotice>);
    {
        let (access, original, draft, id) = (access.clone(), original.clone(), draft.clone(), props.id.clone());
        use_effect_with((*reload, props.id.clone(), access.is_some()), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    let result = load(&access, &id).await;
                    draft.set(result.as_ref().ok().cloned());
                    original.set(Some(result));
                });
            }
        });
    }
    let (Some(access), Some(Ok(before)), Some(edit)) = (access, (*original).clone(), (*draft).clone()) else {
        return match &*original {
            Some(Err(error)) => error.render_error_message(),
            _ => loading("Lade Album …"),
        };
    };
    let toggle = |select: fn(&mut AlbumData) -> &mut HashSet<Box<str>>| {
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
    let text = |apply: fn(&mut AlbumData, String)| {
        let draft = draft.clone();
        Callback::from(move |value: String| {
            if let Some(mut data) = (*draft).clone() {
                apply(&mut data, value);
                draft.set(Some(data));
            }
        })
    };
    let changed = edit != before;
    let save = {
        let (access, message, reload, before, edit, id) =
            (access.clone(), message.clone(), reload.clone(), before.clone(), edit.clone(), props.id.clone());
        Callback::from(move |_| {
            let (access, message, reload, before, edit, id) =
                (access.clone(), message.clone(), reload.clone(), before.clone(), edit.clone(), id.clone());
            spawn_local(async move {
                let result: Result<(), DataAccessError> = async {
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
                    if edit.name != before.name || edit.fnch != before.fnch || edit.timescoring != before.timescoring || edit.autoadd != before.autoadd {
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
                .await;
                match result {
                    Ok(()) => {
                        // the stored details (title in the header, album list) follow
                        // the server writes the new title into its index a few seconds after the change
                        let (access, id, wanted) = (access.clone(), id.clone(), edit.name.trim().to_string());
                        spawn_local(async move {
                            for _ in 0..10 {
                                match access.refresh_album_details(&id).await {
                                    Ok(Some(name)) if *name == *wanted => break,
                                    Ok(_) if wanted.is_empty() => break,
                                    _ => {}
                                }
                                yew::platform::time::sleep(std::time::Duration::from_secs(3)).await;
                            }
                        });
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
    let body = match *tab {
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
    let onselect = {
        let tab = tab.clone();
        Callback::from(move |value: Section| tab.set(value))
    };
    html! {
        <AdminPage>
            <Tabs<Section> detached=true selected={*tab} {onselect}>
                <Tab<Section> index={Section::Details} title="Details"/>
                <Tab<Section> index={Section::Users} title={format!("Nutzer ({})", edit.users.len())}/>
                <Tab<Section> index={Section::Groups} title={format!("Gruppen ({})", edit.groups.len())}/>
            </Tabs<Section>>
            <crate::utils::unsaved::UnsavedGuard {changed}/>
            {body}
            {(*message).as_ref().map(notice)}
            <Flex space_items={[SpaceItems::Small]}>
                <FlexItem><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} disabled={!changed} onclick={save} label="Speichern"/></FlexItem>
                <FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={!changed} onclick={discard} label="Verwerfen"/></FlexItem>
            </Flex>
        </AdminPage>
    }
}

#[derive(Properties, PartialEq)]
pub struct ManageLinkProps {
    pub id: String,
}

/// The way from an album to its settings; only shown to administrators.
#[function_component]
pub fn ManageLink(props: &ManageLinkProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let admin = use_state(|| false);
    {
        let (access, admin) = (access.clone(), admin.clone());
        use_effect_with(access.is_some(), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    if let Ok(data) = access.graphql::<OverviewCurrentUser>(overview_current_user::Variables {}).await {
                        admin.set(data.current_user.is_some_and(|u| u.can_manage_users.unwrap_or(false)));
                    }
                });
            }
        });
    }
    if !*admin {
        return html! {};
    }
    let to = AppRoute::Album { id: props.id.clone(), view: AlbumRoute::Manage };
    html! {<Link<AppRoute> {to}>{"Verwalten"}</Link<AppRoute>>}
}
