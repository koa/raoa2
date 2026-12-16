//! Header of the pages: "up" arrow and title on narrow screens, breadcrumbs on wide ones (see the css
//! `.header-nav` in local.scss). Both follow the route tree (`AppRoute::parent`), not the browser history.

use crate::pages::app::routing::AppRoute;
use patternfly_yew::prelude::{
    Breadcrumb, BreadcrumbRouterItem, Icon, Toolbar, ToolbarContent, ToolbarItem,
};
use yew::{function_component, html, html_nested, Html, Properties};
use yew_nested_router::components::Link;

#[derive(Clone, PartialEq, Properties)]
pub struct PageHeaderProps {
    pub route: AppRoute,
}

#[function_component]
pub fn PageHeader(props: &PageHeaderProps) -> Html {
    let route = &props.route;
    let up = route.parent().map(|to| {
        html! {
            <Link<AppRoute> {to}>
                <span class="header-up" role="img" aria-label="Eine Ebene höher">{Icon::AngleLeft}</span>
            </Link<AppRoute>>
        }
    });
    let crumbs = route.trail().into_iter().map(|to| {
        let label = to.label();
        html_nested! {<BreadcrumbRouterItem<AppRoute> {to}>{label}</BreadcrumbRouterItem<AppRoute>>}
    });
    html! {
        <div class="header-bar">
        <Toolbar>
            <ToolbarContent>
                <ToolbarItem>
                    <div class="header-nav">
                        {up}
                        <span class="header-title">{route.label()}</span>
                        <div class="header-crumbs"><Breadcrumb>{for crumbs}</Breadcrumb></div>
                    </div>
                </ToolbarItem>
                <ToolbarItem>
                    // the page may put its functions here (portal, e.g. the album)
                    <div id="header-actions" class="header-actions"></div>
                </ToolbarItem>
            </ToolbarContent>
        </Toolbar>
        </div>
    }
}
