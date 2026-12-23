use crate::{
    components::admin::{loading, AdminContext, AdminPage},
    data::{
        server_api::graphql::model::{
            admin_list_groups, admin_list_users, list_pending_requests, AdminListGroups, AdminListUsers,
            ListPendingRequests,
        },
        DataAccess, DataAccessError,
    },
    pages::app::routing::{AdminRoute, AppRoute},
};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Card, CardBody, CardTitle, List, ListItem, ListType,
};
use yew::{html, html_nested, Component, Context, Html};
use yew_nested_router::components::Link;

#[derive(Clone, PartialEq)]
pub struct Counts {
    requests: usize,
    users: usize,
    groups: usize,
}

async fn load(access: &DataAccess) -> Result<Counts, DataAccessError> {
    let requests = access
        .graphql::<ListPendingRequests>(list_pending_requests::Variables {})
        .await?;
    let users = access.graphql::<AdminListUsers>(admin_list_users::Variables {}).await?;
    let groups = access
        .graphql::<AdminListGroups>(admin_list_groups::Variables {})
        .await?;
    Ok(Counts {
        requests: requests.list_pending_requests.len(),
        users: users.list_users.len(),
        groups: groups.list_groups.len(),
    })
}

/// What the update of the groups shows.
pub enum UpdateState {
    Loading,
    Done(crate::pages::admin::fnch::GroupUpdate),
    Failed(crate::pages::admin::fnch::UpdateError),
}

/// The administration: what waits for the administrator first, then the people and the photos.
pub struct Manage {
    context: AdminContext,
    state: Option<Result<Counts, DataAccessError>>,
    update: Option<UpdateState>,
}

pub enum ManageMessage {
    Loaded(Result<Counts, DataAccessError>),
    UpdateGroups,
    Updated(UpdateState),
}

impl Component for Manage {
    type Message = ManageMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let context = AdminContext::new(ctx.link());
        if let Some(access) = context.access() {
            ctx.link()
                .send_future(async move { ManageMessage::Loaded(load(&access).await) });
        }
        Self {
            context,
            state: None,
            update: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            ManageMessage::Loaded(result) => self.state = Some(result),
            ManageMessage::UpdateGroups => {
                let Some(access) = self.context.access() else {
                    return false;
                };
                self.update = Some(UpdateState::Loading);
                ctx.link().send_future(async move {
                    ManageMessage::Updated(match crate::pages::admin::fnch::update_groups(&access).await {
                        Ok(done) => UpdateState::Done(done),
                        Err(error) => UpdateState::Failed(error),
                    })
                });
            }
            ManageMessage::Updated(state) => self.update = Some(state),
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let counts = match &self.state {
            None => return loading("Lade …"),
            Some(Err(error)) => return html! {<AdminPage>{error.render_error_message()}</AdminPage>},
            Some(Ok(counts)) => counts.clone(),
        };
        let link = |to: AppRoute, label: &str, count: Option<usize>| {
            let text = match count {
                Some(count) => format!("{label} ({count})"),
                None => label.to_string(),
            };
            html_nested! {<ListItem><Link<AppRoute> {to}>{text}</Link<AppRoute>></ListItem>}
        };
        let update_groups = ctx.link().callback(|_| ManageMessage::UpdateGroups);
        let update_result = self.update.as_ref().map(|state| {
            let (kind, text) = match state {
                UpdateState::Loading => (
                    AlertType::Info,
                    "Daten von info.swiss-equestrian.ch laden …".to_string(),
                ),
                UpdateState::Done(done) => (AlertType::Info, done.to_string()),
                UpdateState::Failed(error) => (AlertType::Danger, error.to_string()),
            };
            html! {<Alert inline=true r#type={kind} title={text}/>}
        });
        let requests = (counts.requests > 0).then(|| {
            html! {
                <Alert r#type={AlertType::Warning} title={format!("{} offene Anträge", counts.requests)}>
                    <Link<AppRoute> to={AppRoute::Admin { page: AdminRoute::Requests }}>{"Neue Nutzer warten auf Freigabe"}</Link<AppRoute>>
                </Alert>
            }
        });
        html! {
            <AdminPage>
                {requests}
                <Card>
                    <CardTitle>{"Personen"}</CardTitle>
                    <CardBody>
                        <List r#type={ListType::Bordered}>
                            {for [
                                link(AppRoute::Admin { page: AdminRoute::Requests }, "Offene Anträge", Some(counts.requests)),
                                link(AppRoute::Admin { page: AdminRoute::Users }, "Nutzer", Some(counts.users)),
                                link(AppRoute::Admin { page: AdminRoute::Groups }, "Gruppen", Some(counts.groups)),
                            ]}
                        </List>
                        <p style="margin-top: var(--pf-t--global--spacer--md)">
                            <Button variant={ButtonVariant::Secondary} onclick={update_groups}
                                label="Gruppen von Swiss Equestrian aktualisieren"/>
                        </p>
                        {update_result}
                    </CardBody>
                </Card>
                <Card>
                    <CardTitle>{"Fotos"}</CardTitle>
                    <CardBody>
                        <List r#type={ListType::Bordered}>
                            {for [
                                link(AppRoute::Import, "Fotos importieren", None),
                                link(AppRoute::Sync, "Alben sichern (Sync-Skript)", None),
                                link(AppRoute::Admin { page: AdminRoute::Peers }, "Gegenstellen (andere Instanzen)", None),
                            ]}
                        </List>
                    </CardBody>
                </Card>
            </AdminPage>
        }
    }
}
