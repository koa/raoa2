use crate::{
    components::{admin::PersonRow, login::LoginControl},
    data::{
        server_api::graphql::model::{
            list_pending_requests, overview_current_user, ListPendingRequests, OverviewCurrentUser,
        },
        DataAccess,
    },
    pages::app::routing::{AdminRoute, AlbumRoute, AppRoute},
    utils::{
        online::{is_online, listen_online, OnlineGuard},
        watch::{spawn_watch, WatchGuard},
    },
};
use patternfly_yew::prelude::{Badge, Icon, Nav, NavGroup, NavList, NavRouterItem};
use std::rc::Rc;
use yew::{
    html, html_nested, Callback, Children, Component, Context, ContextHandle, ContextProvider, Html, Properties,
};
use yew_nested_router::{components::Link, prelude::RouterContext};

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

/// Context of the `NavInfoProvider`: asks it to read the user and the number of open requests again (after a page
/// has handled a request, the number in the menu would otherwise stay as it was at the sign-in).
#[derive(Clone, Debug, PartialEq)]
pub struct NavRefresh(pub Callback<()>);

async fn load_nav_info(access: Rc<DataAccess>) -> NavInfo {
    let Ok(data) = access
        .graphql::<OverviewCurrentUser>(overview_current_user::Variables {})
        .await
    else {
        return NavInfo::default();
    };
    let Some(user) = data.current_user else {
        return NavInfo::default();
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
    NavInfo {
        name: user.info.as_ref().and_then(|i| i.name.clone()),
        email: user.info.as_ref().and_then(|i| i.email.clone()),
        picture: user.info.as_ref().and_then(|i| i.picture.clone()),
        can_edit: user.can_edit.unwrap_or(false),
        can_manage_users,
        open_requests,
    }
}

#[derive(Properties, PartialEq)]
pub struct NavInfoProviderProps {
    #[prop_or_default]
    pub children: Children,
}

pub enum NavInfoMessage {
    /// the session changed: load the user again
    Reload,
    Loaded {
        generation: u32,
        info: NavInfo,
    },
}

/// Loads the user (again after another sign-in) and gives it to `SideNav` and `BottomTabs` below it as a `NavInfo`
/// context. Without a user the navigation shows the albums only.
pub struct NavInfoProvider {
    info: NavInfo,
    refresh: NavRefresh,
    access: Option<Rc<DataAccess>>,
    /// the answer of an older load is dropped
    generation: u32,
    _watch: Option<WatchGuard>,
    _context: Option<ContextHandle<Rc<DataAccess>>>,
}

impl Component for NavInfoProvider {
    type Message = NavInfoMessage;
    type Properties = NavInfoProviderProps;

    fn create(ctx: &Context<Self>) -> Self {
        // without data access there is no session and the navigation stays empty
        let (access, context) = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        let watch = access.as_ref().map(|access| {
            ctx.link().send_message(NavInfoMessage::Reload);
            spawn_watch(ctx.link(), access.login_data().clone(), |_| NavInfoMessage::Reload)
        });
        Self {
            info: NavInfo::default(),
            refresh: NavRefresh(ctx.link().callback(|()| NavInfoMessage::Reload)),
            access,
            generation: 0,
            _watch: watch,
            _context: context,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            NavInfoMessage::Reload => {
                if let Some(access) = self.access.clone() {
                    self.generation += 1;
                    let generation = self.generation;
                    ctx.link().send_future(async move {
                        NavInfoMessage::Loaded {
                            generation,
                            info: load_nav_info(access).await,
                        }
                    });
                }
                false
            }
            NavInfoMessage::Loaded { generation, info } => {
                if generation != self.generation || self.info == info {
                    return false;
                }
                self.info = info;
                true
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        html! {
            <ContextProvider<NavRefresh> context={self.refresh.clone()}>
                <ContextProvider<NavInfo> context={self.info.clone()}>{ctx.props().children.clone()}</ContextProvider<NavInfo>>
            </ContextProvider<NavRefresh>>
        }
    }
}

fn is_albums(route: &AppRoute) -> bool {
    matches!(route, AppRoute::Home | AppRoute::Albums { .. } | AppRoute::Album { .. })
}
/// Pages that take the whole screen and so have no bottom tabs: the single view of a photo or video and the
/// presentation window. Every other page keeps them (on a narrow screen they are the only navigation).
fn full_screen(route: &AppRoute) -> bool {
    matches!(
        route,
        AppRoute::Album {
            view: AlbumRoute::Entry { .. },
            ..
        } | AppRoute::Presentation
    )
}

fn is_admin_overview(route: &AppRoute) -> bool {
    matches!(
        route,
        AppRoute::Admin {
            page: AdminRoute::Overview
        }
    )
}
fn admin() -> AppRoute {
    AppRoute::Admin {
        page: AdminRoute::Overview,
    }
}

fn badge(count: usize) -> Html {
    if count == 0 {
        html! {}
    } else {
        html! {<Badge>{count}</Badge>}
    }
}

/// The active page of the router (`None` outside of a router).
fn active_route(router: &RouterContext<AppRoute>) -> Option<AppRoute> {
    router.active_target.clone()
}

pub enum RouteMessage {
    Route(Option<AppRoute>),
}

/// "Klassische Oberfläche" (the same page in the classic client) and sign out.
pub struct AccountActions {
    route: Option<AppRoute>,
    _router: Option<ContextHandle<RouterContext<AppRoute>>>,
}

impl Component for AccountActions {
    type Message = RouteMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let callback = ctx
            .link()
            .callback(|router: RouterContext<AppRoute>| RouteMessage::Route(active_route(&router)));
        let (route, handle) = match ctx.link().context::<RouterContext<AppRoute>>(callback) {
            Some((router, handle)) => (active_route(&router), Some(handle)),
            None => (None, None),
        };
        Self { route, _router: handle }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        let RouteMessage::Route(route) = msg;
        self.route = route;
        true
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        let route = self.route.clone().unwrap_or_else(AppRoute::albums);
        html! {
            <div class="account-actions">
                <a class="ui-switch" href={route.classic_url()} title="Zur klassischen Oberfläche wechseln">{"Klassische Oberfläche"}</a>
                <LoginControl/>
            </div>
        }
    }
}

pub enum SideNavMessage {
    Info(NavInfo),
    Online(bool),
}

/// The sidebar content: the user, the main pages, and for editors and administrators the rest.
pub struct SideNav {
    info: NavInfo,
    /// the Chromecast and the viewer both need the server
    online: bool,
    _online: OnlineGuard,
    _info: Option<ContextHandle<NavInfo>>,
}

impl Component for SideNav {
    type Message = SideNavMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let (info, handle) = match ctx.link().context::<NavInfo>(ctx.link().callback(SideNavMessage::Info)) {
            Some((info, handle)) => (info, Some(handle)),
            None => (NavInfo::default(), None),
        };
        Self {
            info,
            online: is_online(),
            _online: listen_online(ctx.link(), SideNavMessage::Online),
            _info: handle,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            SideNavMessage::Info(info) => self.info = info,
            SideNavMessage::Online(online) => self.online = online,
        }
        true
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        let info = &self.info;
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
                        item(AppRoute::Admin { page: AdminRoute::Peers }, "Gegenstellen"),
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
                        {for self.online.then(|| html_nested! {
                            <NavRouterItem<AppRoute> to={AppRoute::Cast}>{"Chromecast"}</NavRouterItem<AppRoute>>
                        })}
                    </NavList>
                    {photos}
                    {administration}
                </Nav>
            </>
        }
    }
}

pub enum BottomTabsMessage {
    Info(NavInfo),
    Route(Option<AppRoute>),
    ToggleAccount,
}

/// The tabs at the bottom of narrow screens.
pub struct BottomTabs {
    info: NavInfo,
    route: Option<AppRoute>,
    account_open: bool,
    _info: Option<ContextHandle<NavInfo>>,
    _router: Option<ContextHandle<RouterContext<AppRoute>>>,
}

impl Component for BottomTabs {
    type Message = BottomTabsMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let (info, info_handle) = match ctx
            .link()
            .context::<NavInfo>(ctx.link().callback(BottomTabsMessage::Info))
        {
            Some((info, handle)) => (info, Some(handle)),
            None => (NavInfo::default(), None),
        };
        let callback = ctx
            .link()
            .callback(|router: RouterContext<AppRoute>| BottomTabsMessage::Route(active_route(&router)));
        let (route, router_handle) = match ctx.link().context::<RouterContext<AppRoute>>(callback) {
            Some((router, handle)) => (active_route(&router), Some(handle)),
            None => (None, None),
        };
        Self {
            info,
            route,
            account_open: false,
            _info: info_handle,
            _router: router_handle,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            BottomTabsMessage::Info(info) => self.info = info,
            BottomTabsMessage::Route(route) => self.route = route,
            BottomTabsMessage::ToggleAccount => self.account_open = !self.account_open,
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let info = &self.info;
        let route = &self.route;
        if route.as_ref().is_some_and(full_screen) {
            return html! {};
        }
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
        let toggle = ctx.link().callback(|_| BottomTabsMessage::ToggleAccount);
        html! {
            <>
            if self.account_open {
                <div class="account-sheet"><AccountActions/></div>
            }
            <nav class="bottom-tabs" aria-label="Hauptnavigation">
                {tab(AppRoute::albums(), Icon::Image, "Alben", current(is_albums), 0)}
                {tab(AppRoute::Overview, Icon::User, "Übersicht", current(|r| matches!(r, AppRoute::Overview)), 0)}
                {info.can_manage_users.then(|| tab(admin(), Icon::Cog, "Verwalten", current(|r| matches!(r, AppRoute::Admin { .. })), info.open_requests))}
                <button type="button" class={if self.account_open { "bottom-tab current" } else { "bottom-tab" }} onclick={toggle}>
                    <span aria-hidden="true">{Icon::User}</span>
                    <span>{"Konto"}</span>
                </button>
            </nav>
            </>
        }
    }
}

#[cfg(test)]
mod test {
    use super::full_screen;
    use crate::pages::app::routing::{AdminRoute, AlbumRoute, AppRoute};

    fn album(view: AlbumRoute) -> AppRoute {
        AppRoute::Album {
            id: "a".to_string(),
            view,
        }
    }

    #[test]
    fn only_the_single_view_and_the_presentation_hide_the_tabs() {
        let entry = album(AlbumRoute::Entry {
            id: "e".to_string(),
            filter: Default::default(),
            info: None,
        });
        let grid = album(AlbumRoute::Grid {
            filter: Default::default(),
            select: None,
            focus: None,
        });
        assert!(full_screen(&entry));
        assert!(full_screen(&AppRoute::Presentation));
        for route in [
            grid,
            album(AlbumRoute::Manage),
            album(AlbumRoute::Results { class: None }),
            AppRoute::Import,
            AppRoute::Admin {
                page: AdminRoute::Users,
            },
            AppRoute::Admin {
                page: AdminRoute::Peers,
            },
        ] {
            assert!(!full_screen(&route), "{route:?}");
        }
    }
}
