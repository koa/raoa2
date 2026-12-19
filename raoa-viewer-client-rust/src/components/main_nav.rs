//! The navigation of the app: a sidebar on wide screens, tabs at the bottom on narrow ones (see `local.scss`).
//! Both show the same main pages; what the user may not use is left out.

use crate::{
    data::{
        server_api::graphql::model::{
            list_pending_requests, overview_current_user, ListPendingRequests, OverviewCurrentUser,
        },
        DataAccess,
    },
    components::{admin::PersonRow, login::{use_watch, LoginControl}},
    pages::app::routing::{AdminRoute, AppRoute},
};
use patternfly_yew::prelude::{Badge, Icon, Nav, NavGroup, NavList, NavRouterItem};
use std::rc::Rc;
use yew::{
    function_component, hook, html, html_nested, platform::spawn_local, use_context, use_effect_with, use_state, Callback,
    Html, Properties,
};
use yew_nested_router::components::Link;

/// What the navigation needs to know about the signed-in user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavInfo {
    pub name: Option<String>,
    pub email: Option<String>,
    pub picture: Option<String>,
    pub can_edit: bool,
    pub can_manage_users: bool,
    /// number of open access requests (administrators only)
    pub open_requests: usize,
}

/// Loads the user (again after another sign-in). Without a user the navigation shows the albums only.
#[hook]
pub fn use_nav_info() -> NavInfo {
    let access = use_context::<Rc<DataAccess>>();
    // without data access there is no session: a channel that never changes
    let receiver = access.as_ref().map(|a| a.login_data().clone()).unwrap_or_else(|| tokio::sync::watch::channel(None).1);
    let session = use_watch(receiver);
    let info = use_state(NavInfo::default);
    {
        let info = info.clone();
        use_effect_with((access.is_some(), session), move |(_, _)| {
            if let Some(access) = access {
                spawn_local(async move {
                    let Ok(data) = access.graphql::<OverviewCurrentUser>(overview_current_user::Variables {}).await
                    else {
                        info.set(NavInfo::default());
                        return;
                    };
                    let Some(user) = data.current_user else {
                        info.set(NavInfo::default());
                        return;
                    };
                    let can_manage_users = user.can_manage_users.unwrap_or(false);
                    let open_requests = if can_manage_users {
                        access
                            .graphql::<ListPendingRequests>(list_pending_requests::Variables {})
                            .await
                            .map(|r| r.list_pending_requests.len())
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    info.set(NavInfo {
                        name: user.info.as_ref().and_then(|i| i.name.clone()),
                        email: user.info.as_ref().and_then(|i| i.email.clone()),
                        picture: user.info.as_ref().and_then(|i| i.picture.clone()),
                        can_edit: user.can_edit.unwrap_or(false),
                        can_manage_users,
                        open_requests,
                    });
                });
            }
        });
    }
    (*info).clone()
}

fn is_albums(route: &AppRoute) -> bool {
    matches!(route, AppRoute::Home | AppRoute::Albums { .. } | AppRoute::Album { .. })
}
fn is_admin_overview(route: &AppRoute) -> bool {
    matches!(route, AppRoute::Admin { page: AdminRoute::Overview })
}
fn admin() -> AppRoute {
    AppRoute::Admin { page: AdminRoute::Overview }
}

fn badge(count: usize) -> Html {
    if count == 0 {
        html! {}
    } else {
        html! {<Badge>{count}</Badge>}
    }
}

#[derive(Properties, PartialEq)]
pub struct NavProps {
    pub info: NavInfo,
}

/// "Klassische Oberfläche" (the same page in the classic client) and sign out.
#[function_component]
pub fn AccountActions() -> Html {
    let route = yew_nested_router::prelude::use_router::<AppRoute>()
        .and_then(|router| router.active_target.clone())
        .unwrap_or_else(AppRoute::albums);
    html! {
        <div class="account-actions">
            <a class="ui-switch" href={route.classic_url()} title="Zur klassischen Oberfläche wechseln">{"Klassische Oberfläche"}</a>
            <LoginControl/>
        </div>
    }
}

/// The sidebar content: the user, the main pages, and for editors and administrators the rest.
#[function_component]
pub fn SideNav(props: &NavProps) -> Html {
    let info = &props.info;
    // the Chromecast and the viewer both need the server
    let online = crate::utils::online::use_online();
    let item = |to: AppRoute, label: &str| html_nested! {<NavRouterItem<AppRoute> {to}>{label.to_string()}</NavRouterItem<AppRoute>>};
    let user = info.name.as_ref().map(|name| {
        html! {
            <div class="pf-v6-u-p-md">
                <PersonRow name={name.clone()} email={info.email.clone().unwrap_or_default()} picture={info.picture.clone()}/>
            </div>
        }
    });
    let account = html! {<div class="pf-v6-u-px-md pf-v6-u-pb-md"><AccountActions/></div>};
    let photos = (info.can_edit || info.can_manage_users).then(|| {
        html! {
            <NavGroup title="Fotos">
                {for [item(AppRoute::Import, "Importieren")]}
            </NavGroup>
        }
    });
    let administration = info.can_manage_users.then(|| {
        let requests = html_nested! {
            <NavRouterItem<AppRoute> to={AppRoute::Admin { page: AdminRoute::Requests }}>
                {"Offene Anträge "}{badge(info.open_requests)}
            </NavRouterItem<AppRoute>>
        };
        html! {
            <NavGroup title="Verwaltung">
                {for [
                    html_nested! {
                        <NavRouterItem<AppRoute> to={admin()} predicate={Callback::from(|route: AppRoute| is_admin_overview(&route))}>
                            {"Verwalten"}
                        </NavRouterItem<AppRoute>>
                    },
                    requests,
                    item(AppRoute::Admin { page: AdminRoute::Users }, "Nutzer"),
                    item(AppRoute::Admin { page: AdminRoute::Groups }, "Gruppen"),
                    item(AppRoute::Sync, "Alben sichern"),
                ]}
            </NavGroup>
        }
    });
    html! {
        <>
            {user}
            {account}
            <Nav>
                <NavList>
                    <NavRouterItem<AppRoute> to={AppRoute::albums()} predicate={Callback::from(|route: AppRoute| is_albums(&route))}>{"Alben"}</NavRouterItem<AppRoute>>
                    <NavRouterItem<AppRoute> to={AppRoute::Overview}>{"Übersicht"}</NavRouterItem<AppRoute>>
                    <NavRouterItem<AppRoute> to={AppRoute::Presentation}>{"Präsentation"}</NavRouterItem<AppRoute>>
                    {for online.then(|| html_nested! {
                        <NavRouterItem<AppRoute> to={AppRoute::Cast}>{"Chromecast"}</NavRouterItem<AppRoute>>
                    })}
                </NavList>
                {photos}
                {administration}
            </Nav>
        </>
    }
}

/// The tabs at the bottom of narrow screens.
#[function_component]
pub fn BottomTabs(props: &NavProps) -> Html {
    let info = &props.info;
    let route = yew_nested_router::prelude::use_router::<AppRoute>().and_then(|router| router.active_target.clone());
    let current = |check: fn(&AppRoute) -> bool| route.as_ref().is_some_and(check);
    let tab = |to: AppRoute, icon: Icon, label: &str, active: bool, count: usize| {
        let class = if active { "bottom-tab current" } else { "bottom-tab" };
        html! {
            <Link<AppRoute> {to} {class}>
                <span aria-hidden="true">{icon}</span>
                <span>{label.to_string()}</span>
                {badge(count)}
            </Link<AppRoute>>
        }
    };
    // the photos get the whole screen in the albums and the single view
    let top_level = route.as_ref().is_some_and(|r| {
        matches!(r, AppRoute::Home | AppRoute::Albums { .. } | AppRoute::Overview | AppRoute::Admin { page: AdminRoute::Overview })
    });
    // hooks before the early return: the number of hooks must be the same in every render
    let account_open = use_state(|| false);
    let toggle = {
        let account_open = account_open.clone();
        Callback::from(move |_| account_open.set(!*account_open))
    };
    if !top_level {
        return html! {};
    }
    html! {
        <>
        if *account_open {
            <div class="account-sheet"><AccountActions/></div>
        }
        <nav class="bottom-tabs" aria-label="Hauptnavigation">
            {tab(AppRoute::albums(), Icon::Image, "Alben", current(is_albums), 0)}
            {tab(AppRoute::Overview, Icon::User, "Übersicht", current(|r| matches!(r, AppRoute::Overview)), 0)}
            {info.can_manage_users.then(|| tab(admin(), Icon::Cog, "Verwalten", current(|r| matches!(r, AppRoute::Admin { .. })), info.open_requests))}
            <button type="button" class={if *account_open { "bottom-tab current" } else { "bottom-tab" }} onclick={toggle}>
                <span aria-hidden="true">{Icon::User}</span>
                <span>{"Konto"}</span>
            </button>
        </nav>
        </>
    }
}
