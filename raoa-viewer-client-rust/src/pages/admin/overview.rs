use crate::{
    components::admin::{loading, AdminPage, PersonRow},
    data::{
        server_api::graphql::model::{overview_current_user, OverviewCurrentUser},
        DataAccess, DataAccessError,
    },
    pages::app::routing::{AdminRoute, AppRoute},
};
use patternfly_yew::prelude::{Card, CardBody, CardTitle, List, ListItem, ListType};
use std::rc::Rc;
use yew::{function_component, html, html_nested, platform::spawn_local, use_context, use_effect_with, use_state, Html};
use yew_nested_router::components::Link;

/// The start page of the menu: who is signed in and where to go. The administration is shown to administrators.
#[function_component]
pub fn Overview() -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| None::<Result<overview_current_user::ResponseData, DataAccessError>>);
    {
        let (access, state) = (access.clone(), state.clone());
        use_effect_with(access.is_some(), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    state.set(Some(access.graphql::<OverviewCurrentUser>(overview_current_user::Variables {}).await));
                });
            }
        });
    }
    let link = |to: AppRoute, label: &str| {
        html_nested! {<ListItem><Link<AppRoute> {to}>{label.to_string()}</Link<AppRoute>></ListItem>}
    };
    let user = match &*state {
        Some(Ok(data)) => data.current_user.as_ref(),
        _ => None,
    };
    let account = match &*state {
        None => loading("Lade …"),
        Some(Err(error)) => error.render_error_message(),
        Some(Ok(_)) => match user {
            Some(user) => html! {
                <PersonRow
                    name={user.info.as_ref().and_then(|i| i.name.clone()).unwrap_or_default()}
                    email={user.info.as_ref().and_then(|i| i.email.clone()).unwrap_or_default()}
                    picture={user.info.as_ref().and_then(|i| i.picture.clone())}/>
            },
            None => html! {<p>{"Du bist nicht angemeldet oder hast noch keinen Zugang."}</p>},
        },
    };
    let can_import = user.is_some_and(|u| u.can_edit.unwrap_or(false) || u.can_manage_users.unwrap_or(false));
    let admin = user.is_some_and(|u| u.can_manage_users.unwrap_or(false));
    html! {
        <AdminPage>
            <Card><CardBody>{account}</CardBody></Card>
            <Card>
                <CardTitle>{"Seiten"}</CardTitle>
                <CardBody><List r#type={ListType::Bordered}>{for [Some(link(AppRoute::albums(), "Alben")), can_import.then(|| link(AppRoute::Import, "Import")), Some(link(AppRoute::Presentation, "Präsentation"))].into_iter().flatten()}</List></CardBody>
            </Card>
            if admin {
                <Card>
                    <CardTitle>{"Verwaltung"}</CardTitle>
                    <CardBody>
                        <List r#type={ListType::Bordered}>
                            {for [
                                link(AppRoute::Admin { page: AdminRoute::Requests }, "Offene Anträge"),
                                link(AppRoute::Admin { page: AdminRoute::Users }, "Nutzer"),
                                link(AppRoute::Admin { page: AdminRoute::Groups }, "Gruppen"),
                                link(AppRoute::Sync, "Alben sichern (Sync)"),
                            ]}
                        </List>
                    </CardBody>
                </Card>
            }
        </AdminPage>
    }
}
