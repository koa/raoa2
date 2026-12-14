use crate::{
    components::admin::{loading, notice, AdminPage, PersonRow},
    data::{
        server_api::graphql::model::{
            accept_request, admin_list_users, link_request_to_user, list_pending_requests, remove_request, AcceptRequest,
            AdminListUsers, LinkRequestToUser, ListPendingRequests, RemoveRequest,
        },
        DataAccess, DataAccessError,
    },
    pages::app::routing::{AdminRoute, AppRoute},
};
use std::{collections::HashMap, rc::Rc};
use patternfly_yew::prelude::{
    Button, ButtonSize, ButtonVariant, Card, CardBody, Flex, FlexItem, FormGroup, FormSelect, FormSelectOption,
    SpaceItems, Stack,
};
use yew::{
    function_component, html, html_nested, platform::spawn_local, use_context, use_effect_with, use_state, Callback,
    Html,
};
use yew_nested_router::prelude::use_router;

#[derive(Clone, PartialEq)]
struct Loaded {
    requests: Vec<list_pending_requests::ListPendingRequestsListPendingRequests>,
    /// id and label of the existing users, sorted
    users: Vec<(String, String)>,
}

fn key(authority: &Option<String>, id: &Option<String>) -> String {
    format!("{}|{}", authority.clone().unwrap_or_default(), id.clone().unwrap_or_default())
}

fn link_error(code: &link_request_to_user::AuthenticationChangeError) -> &'static str {
    use link_request_to_user::AuthenticationChangeError::*;
    match code {
        NOT_ALLOWED => "Keine Berechtigung",
        REQUEST_NOT_FOUND => "Der Antrag existiert nicht mehr",
        USER_NOT_FOUND => "Der Benutzer existiert nicht",
        ALREADY_ASSIGNED => "Diese Anmeldung gehört schon einem Benutzer",
        NOT_ASSIGNED => "Die Anmeldung gehört nicht zu diesem Benutzer",
        LAST_AUTHENTICATION => "Die letzte Anmeldung eines Benutzers bleibt",
        Other(_) => "Unbekannter Fehler",
    }
}

async fn load(access: &DataAccess) -> Result<Loaded, DataAccessError> {
    let requests = access
        .graphql::<ListPendingRequests>(list_pending_requests::Variables {})
        .await?
        .list_pending_requests;
    let mut users: Vec<(String, String)> = access
        .graphql::<AdminListUsers>(admin_list_users::Variables {})
        .await?
        .list_users
        .into_iter()
        .map(|u| {
            let info = u.info;
            let name = info.as_ref().and_then(|i| i.name.clone()).unwrap_or_else(|| u.id.clone());
            let label = match info.and_then(|i| i.email) {
                Some(email) => format!("{name} ({email})"),
                None => name,
            };
            (u.id, label)
        })
        .collect();
    users.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    Ok(Loaded { requests, users })
}

/// The requests for access: accept (creates a user), refuse, or link the login to an existing user.
#[function_component]
pub fn Requests() -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let router = use_router::<AppRoute>();
    let state = use_state(|| None::<Result<Loaded, DataAccessError>>);
    let message = use_state(|| None::<String>);
    let reload = use_state(|| 0u32);
    let chosen = use_state(HashMap::<String, String>::new);

    {
        let access = access.clone();
        let state = state.clone();
        use_effect_with((*reload, access.is_some()), move |_| {
            if let Some(access) = access {
                spawn_local(async move { state.set(Some(load(&access).await)) });
            }
        });
    }
    let Some(access) = access else {
        return loading("Warte auf die Anmeldung …");
    };
    let loaded = match &*state {
        None => return loading("Lade Anträge …"),
        Some(Err(error)) => return error.render_error_message(),
        Some(Ok(loaded)) => loaded.clone(),
    };
    if loaded.requests.is_empty() {
        return html! {<AdminPage><p>{"Keine offenen Anträge."}</p></AdminPage>};
    }

    let cards = loaded.requests.iter().map(|request| {
        let authority = request.authentication_id.as_ref().and_then(|a| a.authority.clone());
        let id = request.authentication_id.as_ref().and_then(|a| a.id.clone());
        let request_key = key(&authority, &id);
        let name = request.data.as_ref().and_then(|d| d.name.clone()).unwrap_or_default();
        let email = request.data.as_ref().and_then(|d| d.email.clone()).unwrap_or_default();
        let picture = request.data.as_ref().and_then(|d| d.picture.clone());
        let selected = chosen.get(&request_key).cloned();

        let accept = {
            let (access, router, message, authority, id, name) =
                (access.clone(), router.clone(), message.clone(), authority.clone(), id.clone(), name.clone());
            Callback::from(move |_| {
                let (access, router, message, authority, id, name) =
                    (access.clone(), router.clone(), message.clone(), authority.clone(), id.clone(), name.clone());
                spawn_local(async move {
                    match access.graphql::<AcceptRequest>(accept_request::Variables { authority, id }).await {
                        Ok(data) => {
                            if let Some(router) = router {
                                router.push(AppRoute::Admin {
                                    page: AdminRoute::User { id: data.create_user.map(|u| u.id).unwrap_or_default() },
                                });
                            }
                        }
                        Err(e) => message.set(Some(format!("{name}: {e}"))),
                    }
                });
            })
        };
        let refuse = {
            let (access, message, reload, authority, id, name) =
                (access.clone(), message.clone(), reload.clone(), authority.clone(), id.clone(), name.clone());
            Callback::from(move |_| {
                let (access, message, reload, authority, id, name) =
                    (access.clone(), message.clone(), reload.clone(), authority.clone(), id.clone(), name.clone());
                spawn_local(async move {
                    match access.graphql::<RemoveRequest>(remove_request::Variables { authority, id }).await {
                        Ok(_) => {
                            message.set(Some(format!("Antrag von {name} entfernt")));
                            reload.set(*reload + 1);
                        }
                        Err(e) => message.set(Some(format!("{name}: {e}"))),
                    }
                });
            })
        };
        let choose = {
            let (chosen, request_key) = (chosen.clone(), request_key.clone());
            Callback::from(move |value: Option<String>| {
                let mut map = (*chosen).clone();
                match value {
                    Some(value) => map.insert(request_key.clone(), value),
                    None => map.remove(&request_key),
                };
                chosen.set(map);
            })
        };
        let link = selected.clone().map(|user_id| {
            let (access, message, reload, authority, id, name) =
                (access.clone(), message.clone(), reload.clone(), authority.clone(), id.clone(), name.clone());
            let onclick = Callback::from(move |_| {
                let (access, message, reload, authority, id, name, user_id) = (
                    access.clone(),
                    message.clone(),
                    reload.clone(),
                    authority.clone(),
                    id.clone(),
                    name.clone(),
                    user_id.clone(),
                );
                spawn_local(async move {
                    match access
                        .graphql::<LinkRequestToUser>(link_request_to_user::Variables { authority, id, user_id })
                        .await
                    {
                        Ok(data) => {
                            let text = match data.assign_request_to_user.error {
                                Some(code) => link_error(&code).to_string(),
                                None => format!("Anmeldung von {name} zugeordnet"),
                            };
                            message.set(Some(text));
                            reload.set(*reload + 1);
                        }
                        Err(e) => message.set(Some(format!("{name}: {e}"))),
                    }
                });
            });
            html_nested! {<FlexItem><Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} {onclick} label="Diesem Benutzer zuordnen"/></FlexItem>}
        });
        html! {
            <Card key={request_key.clone()}>
                <CardBody>
                    <Stack gutter=true>
                    <PersonRow name={name.clone()} {email} {picture}/>
                    {request.reason.clone().filter(|r| !r.is_empty()).map(|reason| html!{<p>{reason}</p>})}
                    <Flex space_items={[SpaceItems::Small]}>
                        <FlexItem><Button variant={ButtonVariant::Primary} size={ButtonSize::Small} onclick={accept} label="Annehmen"/></FlexItem>
                        <FlexItem><Button variant={ButtonVariant::Danger} size={ButtonSize::Small} onclick={refuse} label="Ablehnen"/></FlexItem>
                    </Flex>
                    if !loaded.users.is_empty() {
                        <FormGroup label="Gehört zu einem bestehenden Benutzer">
                            <Flex space_items={[SpaceItems::Small]}>
                                <FlexItem>
                                    <FormSelect<String> value={selected.clone()} onchange={choose} placeholder="Benutzer wählen">
                                        {for loaded.users.iter().map(|(user_id, label)| html_nested!{
                                            <FormSelectOption<String> value={user_id.clone()} description={label.clone()}/>
                                        })}
                                    </FormSelect<String>>
                                </FlexItem>
                                {for link}
                            </Flex>
                        </FormGroup>
                    }
                    </Stack>
                </CardBody>
            </Card>
        }
    });
    html! {
        <AdminPage>
            {(*message).clone().map(notice)}
            {for cards}
        </AdminPage>
    }
}
