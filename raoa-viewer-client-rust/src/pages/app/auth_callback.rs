//! Landing page of a provider that signs in with a redirect (`/auth/callback/:provider`).
//!
//! The provider sends the user here with `code` and `state` (or `error`). The page exchanges the code for the
//! ID token (`login::oidc::finish`), stores it and replaces itself by the page the user came from, so "back"
//! does not lead to this page (see docs/routing-next.md §5).

use crate::{
    data::DataAccess,
    login::{oidc, LoginMethod},
    pages::app::routing::AppRoute,
};
use std::rc::Rc;
use thiserror::Error;
use yew::{
    function_component, html, platform::spawn_local, use_context, use_effect_with, use_state,
    Html, Properties,
};
use yew_nested_router::components::Link;

#[derive(PartialEq, Properties)]
pub struct AuthCallbackProps {
    pub provider: String,
    #[prop_or_default]
    pub code: Option<String>,
    #[prop_or_default]
    pub state: Option<String>,
    #[prop_or_default]
    pub error: Option<String>,
}

#[function_component]
pub fn AuthCallback(props: &AuthCallbackProps) -> Html {
    let access = use_context::<Rc<DataAccess>>().expect("DataAccess context is missing");
    let failure = use_state(|| None::<SignInError>);
    {
        let failure = failure.clone();
        use_effect_with(
            (
                props.provider.clone(),
                props.code.clone(),
                props.state.clone(),
                props.error.clone(),
            ),
            move |(provider, code, state, error)| {
                let (provider, code, state, error) =
                    (provider.clone(), code.clone(), state.clone(), error.clone());
                spawn_local(async move {
                    if let Err(message) = sign_in(&access, &provider, code, state, error).await {
                        failure.set(Some(message));
                    }
                });
            },
        );
    }
    match &*failure {
        Some(message) => html! {
            <div class="pf-v6-u-p-md">
                <p>{format!("Die Anmeldung über „{}“ ist fehlgeschlagen: {message}", props.provider)}</p>
                <Link<AppRoute> to={AppRoute::albums()}>{"Zu den Alben"}</Link<AppRoute>>
            </div>
        },
        None => html! {<div class="pf-v6-u-p-md"><p>{"Anmeldung wird abgeschlossen …"}</p></div>},
    }
}

/// Why the sign-in on the callback page failed. The text is made when it is shown.
#[derive(Debug, Error)]
enum SignInError {
    #[error("Der Anbieter hat die Anmeldung abgelehnt ({0}).")]
    Refused(String),
    #[error("Die Adresse enthält keine Antwort eines Anbieters.")]
    NoAnswer,
    #[error("Der Anbieter ist dem Server nicht bekannt.")]
    UnknownProvider,
    #[error("{0}")]
    Oidc(#[from] oidc::OidcError),
    #[error("Der Browser verweigert die Rückkehr zur Seite.")]
    ReturnRefused,
}

async fn sign_in(
    access: &DataAccess,
    provider: &str,
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
) -> Result<(), SignInError> {
    if let Some(error) = error {
        return Err(SignInError::Refused(error));
    }
    let (Some(code), Some(state)) = (code, state) else {
        return Err(SignInError::NoAnswer);
    };
    let (issuer, client_id) = access
        .providers()
        .iter()
        .find_map(|p| match &p.method {
            LoginMethod::Redirect { issuer, client_id } if &*p.id == provider => {
                Some((issuer.to_string(), client_id.to_string()))
            }
            _ => None,
        })
        .ok_or(SignInError::UnknownProvider)?;
    let (token, target) = oidc::finish(provider, &issuer, &client_id, &code, &state).await?;
    access.update_token(token).await;
    web_sys::window()
        .ok_or(oidc::OidcError::NoWindow)?
        .location()
        .replace(&target)
        .map_err(|_| SignInError::ReturnRefused)
}
