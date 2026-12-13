use crate::{
    data::{
        server_api::graphql::model::{overview_current_user, OverviewCurrentUser},
        DataAccess, DataAccessError,
    },
    pages::app::routing::{AdminRoute, AppRoute},
};
use std::rc::Rc;
use yew::{function_component, html, platform::spawn_local, use_context, use_effect_with, use_state, Html};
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
        html! {<li><Link<AppRoute> {to}>{label.to_string()}</Link<AppRoute>></li>}
    };
    let user = match &*state {
        Some(Ok(data)) => data.current_user.as_ref(),
        _ => None,
    };
    let account = match &*state {
        None => html! {<p>{"Lade …"}</p>},
        Some(Err(error)) => error.render_error_message(),
        Some(Ok(_)) => match user {
            Some(user) => html! {
                <div class="admin-person">
                    {user.info.as_ref().and_then(|i| i.picture.clone()).map(|src| html!{<img class="admin-avatar" {src} alt="" referrerpolicy="no-referrer"/>})}
                    <div>
                        <strong>{user.info.as_ref().and_then(|i| i.name.clone()).unwrap_or_default()}</strong>
                        <div>{user.info.as_ref().and_then(|i| i.email.clone()).unwrap_or_default()}</div>
                    </div>
                </div>
            },
            None => html! {<p>{"Du bist nicht angemeldet oder hast noch keinen Zugang."}</p>},
        },
    };
    let admin = user.is_some_and(|u| u.can_manage_users.unwrap_or(false));
    html! {
        <div class="admin-page">
            <div class="admin-card">{account}</div>
            <div class="admin-card">
                <strong>{"Seiten"}</strong>
                <ul class="admin-list">
                    {link(AppRoute::albums(), "Alben")}
                </ul>
            </div>
            if admin {
                <div class="admin-card">
                    <strong>{"Verwaltung"}</strong>
                    <ul class="admin-list">
                        {link(AppRoute::Admin { page: AdminRoute::Requests }, "Offene Anträge")}
                        {link(AppRoute::Admin { page: AdminRoute::Users }, "Nutzer")}
                        {link(AppRoute::Admin { page: AdminRoute::Groups }, "Gruppen")}
                    </ul>
                </div>
            }
        </div>
    }
}
