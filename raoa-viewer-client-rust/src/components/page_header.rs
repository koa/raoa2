//! Header of the pages: "up" arrow and title on narrow screens, breadcrumbs on wide ones (see the css
//! `.header-nav` in local.scss). Both follow the route tree (`AppRoute::parent`), not the browser history.

use crate::pages::app::routing::AppRoute;
use patternfly_yew::prelude::{
    Breadcrumb, BreadcrumbRouterItem, Toolbar, ToolbarContent, ToolbarElementModifier, ToolbarItem,
};
use yew::{function_component, html, html_nested, Html, Properties};
use yew_nested_router::components::Link;

#[derive(Clone, PartialEq, Properties)]
pub struct PageHeaderProps {
    pub route: AppRoute,
    /// The element the login button is rendered into.
    pub login_button: Html,
}

#[function_component]
pub fn PageHeader(props: &PageHeaderProps) -> Html {
    let route = &props.route;
    let up = route.parent().map(|to| {
        html! {
            <Link<AppRoute> {to}>
                <span class="header-up" role="img" aria-label="Eine Ebene höher">
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M20 11H7.83l5.59-5.59L12 4l-8 8 8 8 1.41-1.41L7.83 13H20v-2z"/></svg>
                </span>
            </Link<AppRoute>>
        }
    });
    let crumbs = route.trail().into_iter().map(|to| {
        let label = to.label();
        html_nested! {<BreadcrumbRouterItem<AppRoute> {to}>{label}</BreadcrumbRouterItem<AppRoute>>}
    });
    html! {
        <Toolbar>
            <ToolbarContent>
                <ToolbarItem>
                    <div class="header-nav">
                        {up}
                        <span class="header-title">{route.label()}</span>
                        <div class="header-crumbs"><Breadcrumb>{for crumbs}</Breadcrumb></div>
                    </div>
                </ToolbarItem>
                <ToolbarItem modifiers={[ToolbarElementModifier::End]}>
                    <Link<AppRoute> to={AppRoute::Overview}>{"Menü"}</Link<AppRoute>>
                </ToolbarItem>
                <ToolbarItem>
                    <a class="ui-switch" href={route.classic_url()} title="Zur klassischen Oberfläche wechseln"><span class="ui-switch-long">{"Klassische Oberfläche"}</span><span class="ui-switch-short">{"Klassisch"}</span></a>
                </ToolbarItem>
                <ToolbarItem>
                    {props.login_button.clone()}
                </ToolbarItem>
            </ToolbarContent>
        </Toolbar>
    }
}
