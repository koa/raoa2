//! Landing page of a provider that signs in with a redirect (`/auth/callback/:provider`).
//!
//! Only Google exists today and signs in without leaving the page, so no provider uses this address yet. The
//! page is the place for the second half of a redirect sign-in (check `state`, exchange `code`, replace the
//! address by the page the user came from, see docs/routing-next.md §5).

use crate::pages::app::routing::AppRoute;
use yew::{function_component, html, Html, Properties};
use yew_nested_router::components::Link;

#[derive(PartialEq, Properties)]
pub struct AuthCallbackProps {
    pub provider: String,
}

#[function_component]
pub fn AuthCallback(props: &AuthCallbackProps) -> Html {
    html! {
        <div class="auth-callback">
            <p>{format!("Die Anmeldung über „{}“ wird noch nicht unterstützt.", props.provider)}</p>
            <Link<AppRoute> to={AppRoute::albums()}>{"Zu den Alben"}</Link<AppRoute>>
        </div>
    }
}
