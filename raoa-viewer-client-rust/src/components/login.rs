//! Sign-in window and the sign-in button of the header.
//!
//! The window lies over the current page and has no route: the address and the history stay as they are, so the
//! user is still where they were after signing in (and "back" does not lead to a login page).

use crate::{
    data::{DataAccess, LoginState},
    login::{google, oidc, LoginMethod, LoginProvider},
};
use gloo::events::EventListener;
use patternfly_yew::prelude::{Button, ButtonVariant};
use std::{cell::Cell, rc::Rc};
use tokio::sync::watch;
use web_sys::HtmlElement;
use yew::{
    function_component, hook, html, platform::spawn_local, use_context, use_effect_with,
    use_node_ref, use_state, Callback, Html, Properties,
};

/// The current value of a watch channel; the component renders again when it changes.
#[hook]
fn use_watch<T: Clone + PartialEq + 'static>(receiver: watch::Receiver<T>) -> T {
    let state = use_state(|| receiver.borrow().clone());
    {
        let state = state.clone();
        use_effect_with((), move |_| {
            let active = Rc::new(Cell::new(true));
            let flag = active.clone();
            let mut receiver = receiver;
            spawn_local(async move {
                while receiver.changed().await.is_ok() && flag.get() {
                    state.set(receiver.borrow().clone());
                }
            });
            move || active.set(false)
        });
    }
    (*state).clone()
}

#[derive(Properties, PartialEq)]
pub struct LoginOverlayProps {
    pub access: Rc<DataAccess>,
}

/// The sign-in window; only visible while a sign-in is required.
#[function_component]
pub fn LoginOverlay(props: &LoginOverlayProps) -> Html {
    let access = &props.access;
    let state = use_watch(access.login_state());
    {
        // another tab signed in, or the page comes back from the browser cache
        let access = access.clone();
        use_effect_with((), move |_| {
            let listeners = web_sys::window().map(|window| {
                ["pageshow", "storage"].map(|event| {
                    let access = access.clone();
                    EventListener::new(&window, event, move |_| {
                        let access = access.clone();
                        spawn_local(async move { access.refresh_session().await });
                    })
                })
            });
            move || drop(listeners)
        });
    }
    if state != LoginState::Required {
        return html! {};
    }
    let on_token = {
        let access = access.clone();
        Callback::from(move |token: Box<str>| {
            let access = access.clone();
            spawn_local(async move { access.update_token(token).await });
        })
    };
    let dismiss = {
        let access = access.clone();
        Callback::from(move |_| access.dismiss_login())
    };
    let providers = access.providers().iter().map(|provider| {
        html! {
            <div class="login-provider" key={provider.id.to_string()}>
                <ProviderButton provider={provider.clone()} on_token={on_token.clone()}/>
            </div>
        }
    });
    html! {
        <div class="pf-v6-c-backdrop login-overlay">
            <div class="pf-v6-l-bullseye">
                <div class="pf-v6-c-modal-box pf-m-sm" role="dialog" aria-modal="true" aria-labelledby="login-title">
                    <div class="pf-v6-c-modal-box__header">
                        <h1 class="pf-v6-c-modal-box__title" id="login-title">
                            <span class="pf-v6-c-modal-box__title-text">{"Anmeldung erforderlich"}</span>
                        </h1>
                    </div>
                    <div class="pf-v6-c-modal-box__body">
                        <p>{"Du bist nicht angemeldet oder die Sitzung ist abgelaufen. Melde dich an, um die aktuellen Inhalte zu laden."}</p>
                        {for providers}
                    </div>
                    <div class="pf-v6-c-modal-box__footer">
                        <Button variant={ButtonVariant::Link} label="Ohne Anmeldung weiter" onclick={dismiss}/>
                    </div>
                </div>
            </div>
        </div>
    }
}

#[derive(Properties, PartialEq)]
struct ProviderButtonProps {
    provider: LoginProvider,
    on_token: Callback<Box<str>>,
}

/// The sign-in button of one provider; a provider with another way to sign in is a further `match` arm.
#[function_component]
fn ProviderButton(props: &ProviderButtonProps) -> Html {
    match &props.provider.method {
        LoginMethod::GoogleIdentity { client_id } => {
            html! {<GoogleButton client_id={client_id.to_string()} on_token={props.on_token.clone()}/>}
        }
        LoginMethod::Redirect { issuer, client_id } => {
            html! {<RedirectButton id={props.provider.id.to_string()} title={props.provider.title.to_string()}
                issuer={issuer.to_string()} client_id={client_id.to_string()}/>}
        }
    }
}

#[derive(Properties, PartialEq)]
struct RedirectButtonProps {
    id: String,
    title: String,
    issuer: String,
    client_id: String,
}

/// "Anmelden mit …": leaves the page for the provider and comes back to the callback page.
#[function_component]
fn RedirectButton(props: &RedirectButtonProps) -> Html {
    let error = use_state(|| None::<String>);
    let onclick = {
        let error = error.clone();
        let (id, issuer, client_id) = (props.id.clone(), props.issuer.clone(), props.client_id.clone());
        Callback::from(move |_| {
            let (error, id, issuer, client_id) = (error.clone(), id.clone(), issuer.clone(), client_id.clone());
            error.set(None);
            spawn_local(async move {
                if let Err(message) = oidc::start(&id, &issuer, &client_id).await {
                    error.set(Some(message));
                }
            });
        })
    };
    html! {
        <>
            <Button variant={ButtonVariant::Primary} label={format!("Anmelden mit {}", props.title)} {onclick}/>
            if let Some(message) = &*error {
                <p class="login-error">{format!("Die Anmeldung konnte nicht gestartet werden: {message}")}</p>
            }
        </>
    }
}

#[derive(Properties, PartialEq)]
struct GoogleButtonProps {
    client_id: String,
    on_token: Callback<Box<str>>,
}

#[function_component]
fn GoogleButton(props: &GoogleButtonProps) -> Html {
    let node = use_node_ref();
    {
        let on_token = props.on_token.clone();
        use_effect_with((props.client_id.clone(), node.clone()), move |(client_id, node)| {
            if let Some(container) = node.cast::<HtmlElement>() {
                google::mount_button(client_id, container, on_token);
            }
        });
    }
    html! {<div class="login-google" ref={node}></div>}
}

/// "Anmelden" while there is no valid session, otherwise "Abmelden".
#[function_component]
pub fn LoginControl() -> Html {
    let access = use_context::<Rc<DataAccess>>().expect("DataAccess context is missing");
    let session = use_watch(access.login_data().clone());
    let signed_in = session.map(|s| s.is_token_valid()).unwrap_or(false);
    let onclick = {
        let access = access.clone();
        Callback::from(move |_| {
            if signed_in {
                let access = access.clone();
                spawn_local(async move { access.logout().await });
            } else {
                access.request_login();
            }
        })
    };
    html! {
        <Button variant={ButtonVariant::Secondary} label={if signed_in {"Abmelden"} else {"Anmelden"}} {onclick}/>
    }
}
