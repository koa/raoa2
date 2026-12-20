use crate::{
    components::{
        admin::{loading, notice, AdminContext, AdminNotice, AdminPage, PersonRow},
        main_nav::NavRefresh,
    },
    data::{
        server_api::graphql::model::{
            accept_request, admin_list_users, link_request_to_user, list_pending_requests, remove_request,
            AcceptRequest, AdminListUsers, LinkRequestToUser, ListPendingRequests, RemoveRequest,
        },
        DataAccess, DataAccessError,
    },
    pages::app::routing::{AdminRoute, AppRoute},
};
use patternfly_yew::prelude::{
    Button, ButtonSize, ButtonVariant, Card, CardBody, Flex, FlexItem, FormGroup, FormSelect, FormSelectOption,
    SpaceItems, Stack,
};
use std::collections::HashMap;
use yew::context::ContextHandle;
use yew::{html, html_nested, Component, Context, Html};

#[derive(Clone, PartialEq)]
pub struct Loaded {
    requests: Box<[list_pending_requests::ListPendingRequestsListPendingRequests]>,
    /// id and label of the existing users, sorted
    users: Box<[(Box<str>, Box<str>)]>,
}

fn key(authority: &Option<String>, id: &Option<String>) -> String {
    format!(
        "{}|{}",
        authority.clone().unwrap_or_default(),
        id.clone().unwrap_or_default()
    )
}

async fn load(access: &DataAccess) -> Result<Loaded, DataAccessError> {
    let requests = access
        .graphql::<ListPendingRequests>(list_pending_requests::Variables {})
        .await?
        .list_pending_requests;
    let mut users: Vec<(Box<str>, Box<str>)> = access
        .graphql::<AdminListUsers>(admin_list_users::Variables {})
        .await?
        .list_users
        .into_iter()
        .map(|u| {
            let info = u.info;
            let name = info
                .as_ref()
                .and_then(|i| i.name.clone())
                .unwrap_or_else(|| u.id.clone());
            let label = match info.and_then(|i| i.email) {
                Some(email) => format!("{name} ({email})"),
                None => name,
            };
            (u.id.into(), label.into())
        })
        .collect();
    users.sort_by_key(|user| user.1.to_lowercase());
    Ok(Loaded {
        requests: requests.into(),
        users: users.into(),
    })
}

/// The request a button acts on: the login of the person and the name that is shown in the messages.
#[derive(Clone)]
pub struct RequestRef {
    authority: Option<String>,
    id: Option<String>,
    name: Box<str>,
}

/// The requests for access: accept (creates a user), refuse, or link the login to an existing user.
pub struct Requests {
    context: AdminContext,
    /// tells the menu to count the open requests again
    nav_refresh: Option<NavRefresh>,
    _nav_handle: Option<ContextHandle<NavRefresh>>,
    /// number of the last load; an answer of an older load is dropped
    generation: u32,
    state: Option<Result<Loaded, DataAccessError>>,
    message: Option<AdminNotice>,
    /// the existing user chosen per request (key of `key`)
    chosen: HashMap<String, String>,
}

pub enum RequestsMessage {
    Loaded(u32, Result<Loaded, DataAccessError>),
    Accept(RequestRef),
    /// the id of the new user, or what went wrong
    Accepted(Result<String, AdminNotice>),
    Refuse(RequestRef),
    Link(RequestRef, String),
    /// the answer of refuse or link: what to tell and whether the list is read again
    Done(AdminNotice, bool),
    Choose(String, Option<String>),
}

impl Requests {
    fn refresh_menu(&self) {
        if let Some(refresh) = &self.nav_refresh {
            refresh.0.emit(());
        }
    }

    fn load(&mut self, ctx: &Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        if let Some(access) = self.context.access() {
            ctx.link()
                .send_future(async move { RequestsMessage::Loaded(generation, load(&access).await) });
        }
    }
}

impl Component for Requests {
    type Message = RequestsMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let (nav_refresh, _nav_handle) = match ctx.link().context::<NavRefresh>(yew::Callback::noop()) {
            Some((refresh, handle)) => (Some(refresh), Some(handle)),
            None => (None, None),
        };
        let mut this = Self {
            context: AdminContext::new(ctx.link()),
            nav_refresh,
            _nav_handle,
            generation: 0,
            state: None,
            message: None,
            chosen: HashMap::new(),
        };
        this.load(ctx);
        this
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            RequestsMessage::Loaded(generation, result) => {
                if generation != self.generation {
                    return false;
                }
                self.state = Some(result);
                self.refresh_menu();
            }
            RequestsMessage::Accept(RequestRef { authority, id, name }) => {
                let Some(access) = self.context.access() else {
                    return false;
                };
                ctx.link().send_future(async move {
                    RequestsMessage::Accepted(
                        match access
                            .graphql::<AcceptRequest>(accept_request::Variables { authority, id })
                            .await
                        {
                            Ok(data) => Ok(data.create_user.map(|u| u.id).unwrap_or_default()),
                            Err(error) => Err(AdminNotice::RequestFailed { name, error }),
                        },
                    )
                });
                return false;
            }
            RequestsMessage::Accepted(Ok(id)) => {
                self.refresh_menu();
                self.context.navigate(AppRoute::Admin {
                    page: AdminRoute::User { id },
                });
                return false;
            }
            RequestsMessage::Accepted(Err(notice)) => self.message = Some(notice),
            RequestsMessage::Refuse(RequestRef { authority, id, name }) => {
                let Some(access) = self.context.access() else {
                    return false;
                };
                ctx.link().send_future(async move {
                    match access
                        .graphql::<RemoveRequest>(remove_request::Variables { authority, id })
                        .await
                    {
                        Ok(_) => RequestsMessage::Done(AdminNotice::RequestRemoved(name), true),
                        Err(error) => RequestsMessage::Done(AdminNotice::RequestFailed { name, error }, false),
                    }
                });
                return false;
            }
            RequestsMessage::Link(RequestRef { authority, id, name }, user_id) => {
                let Some(access) = self.context.access() else {
                    return false;
                };
                ctx.link().send_future(async move {
                    match access
                        .graphql::<LinkRequestToUser>(link_request_to_user::Variables { authority, id, user_id })
                        .await
                    {
                        Ok(data) => RequestsMessage::Done(
                            match data.assign_request_to_user.error {
                                Some(code) => AdminNotice::LinkRefused(code),
                                None => AdminNotice::RequestAssigned(name),
                            },
                            true,
                        ),
                        Err(error) => RequestsMessage::Done(AdminNotice::RequestFailed { name, error }, false),
                    }
                });
                return false;
            }
            RequestsMessage::Done(notice, reload) => {
                self.message = Some(notice);
                if reload {
                    self.load(ctx);
                }
            }
            RequestsMessage::Choose(request_key, value) => {
                match value {
                    Some(value) => self.chosen.insert(request_key, value),
                    None => self.chosen.remove(&request_key),
                };
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        if self.context.access().is_none() {
            return loading("Warte auf die Anmeldung …");
        }
        let loaded = match &self.state {
            None => return loading("Lade Anträge …"),
            Some(Err(error)) => return error.render_error_message(),
            Some(Ok(loaded)) => loaded,
        };
        if loaded.requests.is_empty() {
            return html! {<AdminPage><p>{"Keine offenen Anträge."}</p></AdminPage>};
        }
        let link = ctx.link();
        let cards = loaded.requests.iter().map(|request| {
            let authority = request.authentication_id.as_ref().and_then(|a| a.authority.clone());
            let id = request.authentication_id.as_ref().and_then(|a| a.id.clone());
            let request_key = key(&authority, &id);
            let name = request.data.as_ref().and_then(|d| d.name.clone()).unwrap_or_default();
            let email = request.data.as_ref().and_then(|d| d.email.clone()).unwrap_or_default();
            let picture = request.data.as_ref().and_then(|d| d.picture.clone());
            let selected = self.chosen.get(&request_key).cloned();
            let request_ref = RequestRef { authority, id, name: name.as_str().into() };

            let accept = {
                let request_ref = request_ref.clone();
                link.callback(move |_| RequestsMessage::Accept(request_ref.clone()))
            };
            let refuse = {
                let request_ref = request_ref.clone();
                link.callback(move |_| RequestsMessage::Refuse(request_ref.clone()))
            };
            let choose = {
                let request_key = request_key.clone();
                link.callback(move |value: Option<String>| RequestsMessage::Choose(request_key.clone(), value))
            };
            let assign = selected.clone().map(|user_id| {
                let request_ref = request_ref.clone();
                let onclick = link.callback(move |_| RequestsMessage::Link(request_ref.clone(), user_id.clone()));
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
                                                <FormSelectOption<String> value={user_id.to_string()} description={label.to_string()}/>
                                            })}
                                        </FormSelect<String>>
                                    </FlexItem>
                                    {for assign}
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
                {self.message.as_ref().map(notice)}
                {for cards}
            </AdminPage>
        }
    }
}
