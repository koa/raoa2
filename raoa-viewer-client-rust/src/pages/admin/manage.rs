use crate::{
    components::admin::{loading, AdminPage},
    data::{
        server_api::graphql::model::{
            admin_list_groups, admin_list_users, list_pending_requests, AdminListGroups, AdminListUsers,
            ListPendingRequests,
        },
        DataAccess, DataAccessError,
    },
    pages::app::routing::{AdminRoute, AppRoute},
};
use patternfly_yew::prelude::{Alert, AlertType, Button, ButtonVariant, Card, CardBody, CardTitle, List, ListItem, ListType};
use std::rc::Rc;
use yew::{function_component, html, html_nested, platform::spawn_local, use_context, use_effect_with, use_state, Html};
use yew_nested_router::components::Link;

#[derive(Clone, PartialEq)]
struct Counts {
    requests: usize,
    users: usize,
    groups: usize,
}

async fn load(access: &DataAccess) -> Result<Counts, DataAccessError> {
    let requests = access.graphql::<ListPendingRequests>(list_pending_requests::Variables {}).await?;
    let users = access.graphql::<AdminListUsers>(admin_list_users::Variables {}).await?;
    let groups = access.graphql::<AdminListGroups>(admin_list_groups::Variables {}).await?;
    Ok(Counts {
        requests: requests.list_pending_requests.len(),
        users: users.list_users.len(),
        groups: groups.list_groups.len(),
    })
}

/// The administration: what waits for the administrator first, then the people and the photos.
/// What the update of the groups shows.
enum UpdateState {
    Loading,
    Done(crate::pages::admin::fnch::GroupUpdate),
    Failed(crate::pages::admin::fnch::UpdateError),
}

#[function_component]
pub fn Manage() -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| None::<Result<Counts, DataAccessError>>);
    let update = use_state(|| None::<UpdateState>);
    let access_for_update = access.clone();
    {
        let state = state.clone();
        use_effect_with(access.is_some(), move |_| {
            if let Some(access) = access {
                spawn_local(async move { state.set(Some(load(&access).await)) });
            }
        });
    }
    let counts = match &*state {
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
    let update_groups = {
        let update = update.clone();
        let access = access_for_update.clone();
        yew::Callback::from(move |_| {
            let (update, access) = (update.clone(), access.clone());
            let Some(access) = access else {
                return;
            };
            update.set(Some(UpdateState::Loading));
            spawn_local(async move {
                update.set(Some(match crate::pages::admin::fnch::update_groups(&access).await {
                    Ok(done) => UpdateState::Done(done),
                    Err(error) => UpdateState::Failed(error),
                }));
            });
        })
    };
    let update_result = (*update).as_ref().map(|state| {
        let (kind, text) = match state {
            UpdateState::Loading => (AlertType::Info, "Daten von info.swiss-equestrian.ch laden …".to_string()),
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
                        ]}
                    </List>
                </CardBody>
            </Card>
        </AdminPage>
    }
}
