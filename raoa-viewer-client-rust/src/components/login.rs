//! Sign-in window and the sign-in button of the header.
//!
//! The window lies over the current page and has no route: the address and the history stay as they are, so the
//! user is still where they were after signing in (and "back" does not lead to a login page).

use crate::{
    data::{DataAccess, LoginState},
    login::{google, oidc, LoginMethod, LoginProvider},
    utils::watch::{spawn_watch, WatchGuard},
};
use gloo::events::EventListener;
use patternfly_yew::prelude::{
    Alert, AlertType, Bullseye, Button, ButtonVariant, Modal, ModalBody, ModalFooter, ModalHeader, ModalVariant, Stack,
};
use std::rc::Rc;
use web_sys::HtmlElement;
use yew::{
    function_component, html, platform::spawn_local, Callback, Component, Context, ContextHandle, Html, NodeRef,
    Properties,
};

#[derive(Properties, PartialEq)]
pub struct LoginOverlayProps {
    pub access: Rc<DataAccess>,
}

pub enum LoginOverlayMessage {
    State(LoginState),
}

/// The sign-in window; only visible while a sign-in is required. (`access` is taken once: the app creates it once.)
pub struct LoginOverlay {
    state: LoginState,
    _watch: WatchGuard,
    // another tab signed in, or the page comes back from the browser cache
    _listeners: Option<[EventListener; 2]>,
}

impl Component for LoginOverlay {
    type Message = LoginOverlayMessage;
    type Properties = LoginOverlayProps;

    fn create(ctx: &Context<Self>) -> Self {
        let access = &ctx.props().access;
        let receiver = access.login_state();
        let state = *receiver.borrow();
        let listeners = web_sys::window().map(|window| {
            ["pageshow", "storage"].map(|event| {
                let access = access.clone();
                EventListener::new(&window, event, move |_| {
                    let access = access.clone();
                    spawn_local(async move { access.refresh_session().await });
                })
            })
        });
        Self {
            state,
            _watch: spawn_watch(ctx.link(), receiver, LoginOverlayMessage::State),
            _listeners: listeners,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        let LoginOverlayMessage::State(state) = msg;
        let changed = self.state != state;
        self.state = state;
        changed
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let access = &ctx.props().access;
        if self.state != LoginState::Required {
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
            Callback::from(move |()| access.dismiss_login())
        };
        let providers = access.providers().iter().map(|provider| {
            html! {
                <ProviderButton key={provider.id.to_string()} provider={provider.clone()} on_token={on_token.clone()}/>
            }
        });
        // PatternFly dims the page with a backdrop; patternfly-yew offers it only through its BackdropViewer (a
        // service that opens content on request), but this window is shown by state, so the backdrop element is
        // written here and the window itself is the Modal of patternfly-yew
        html! {
            <div class="pf-v6-c-backdrop login-overlay">
                <Bullseye plain=true>
                    <Modal variant={ModalVariant::Small} onclose={dismiss.clone()} close_button_aria_label="Schliessen">
                        <ModalHeader title="Anmeldung erforderlich"/>
                        <ModalBody>
                            <Stack gutter=true>
                                <p>{"Du bist nicht angemeldet oder die Sitzung ist abgelaufen. Melde dich an, um die aktuellen Inhalte zu laden."}</p>
                                <div class="login-methods">{for providers}</div>
                            </Stack>
                        </ModalBody>
                        <ModalFooter>
                            <Button variant={ButtonVariant::Link} label="Ohne Anmeldung weiter" onclick={dismiss.reform(|_| ())}/>
                        </ModalFooter>
                    </Modal>
                </Bullseye>
            </div>
        }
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
pub struct RedirectButtonProps {
    id: String,
    title: String,
    issuer: String,
    client_id: String,
}

pub enum RedirectButtonMessage {
    Start,
    Failed(oidc::OidcError),
    Started,
}

/// "Anmelden mit …": leaves the page for the provider and comes back to the callback page.
pub struct RedirectButton {
    error: Option<oidc::OidcError>,
}

impl Component for RedirectButton {
    type Message = RedirectButtonMessage;
    type Properties = RedirectButtonProps;

    fn create(_ctx: &Context<Self>) -> Self {
        Self { error: None }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            RedirectButtonMessage::Start => {
                self.error = None;
                let props = ctx.props();
                let (id, issuer, client_id) = (props.id.clone(), props.issuer.clone(), props.client_id.clone());
                ctx.link().send_future(async move {
                    match oidc::start(&id, &issuer, &client_id).await {
                        Ok(()) => RedirectButtonMessage::Started,
                        Err(error) => RedirectButtonMessage::Failed(error),
                    }
                });
                true
            }
            RedirectButtonMessage::Failed(error) => {
                self.error = Some(error);
                true
            }
            RedirectButtonMessage::Started => false,
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let onclick = ctx.link().callback(|_| RedirectButtonMessage::Start);
        html! {
            <>
                <Button variant={ButtonVariant::Primary} block=true label={format!("Anmelden mit {}", ctx.props().title)} {onclick}/>
                if let Some(message) = &self.error {
                    <Alert inline=true r#type={AlertType::Danger} title="Die Anmeldung konnte nicht gestartet werden"><span>{message.to_string()}</span></Alert>
                }
            </>
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct GoogleButtonProps {
    client_id: String,
    on_token: Callback<Box<str>>,
}

/// The button of Google Identity Services, drawn by their script into the container.
pub struct GoogleButton {
    node: NodeRef,
    /// the button must be mounted again after the next render (new client id)
    remount: bool,
}

impl GoogleButton {
    fn mount(&self, props: &GoogleButtonProps) {
        if let Some(container) = self.node.cast::<HtmlElement>() {
            google::mount_button(&props.client_id, container, props.on_token.clone());
        }
    }
}

impl Component for GoogleButton {
    type Message = ();
    type Properties = GoogleButtonProps;

    fn create(_ctx: &Context<Self>) -> Self {
        Self {
            node: NodeRef::default(),
            remount: false,
        }
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        self.remount = old_props.client_id != ctx.props().client_id;
        self.remount
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        html! {<div class="login-google" ref={self.node.clone()}></div>}
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render || self.remount {
            self.remount = false;
            self.mount(ctx.props());
        }
    }
}

pub enum LoginControlMessage {
    SignedIn(bool),
    Click,
}

/// "Anmelden" while there is no valid session, otherwise "Abmelden".
pub struct LoginControl {
    access: Rc<DataAccess>,
    signed_in: bool,
    _watch: WatchGuard,
    _context: ContextHandle<Rc<DataAccess>>,
}

impl Component for LoginControl {
    type Message = LoginControlMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let (access, context) = ctx
            .link()
            .context::<Rc<DataAccess>>(Callback::noop())
            .expect("DataAccess context is missing");
        let receiver = access.login_data().clone();
        let signed_in = receiver.borrow().as_ref().is_some_and(|s| s.is_token_valid());
        let watch = spawn_watch(ctx.link(), receiver, |session| {
            LoginControlMessage::SignedIn(session.is_some_and(|s| s.is_token_valid()))
        });
        Self {
            access,
            signed_in,
            _watch: watch,
            _context: context,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            LoginControlMessage::SignedIn(signed_in) => {
                let changed = self.signed_in != signed_in;
                self.signed_in = signed_in;
                changed
            }
            LoginControlMessage::Click => {
                if self.signed_in {
                    let access = self.access.clone();
                    spawn_local(async move { access.logout().await });
                } else {
                    self.access.request_login();
                }
                false
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let onclick = ctx.link().callback(|_| LoginControlMessage::Click);
        html! {
            <Button variant={ButtonVariant::Secondary} label={if self.signed_in {"Abmelden"} else {"Anmelden"}} {onclick}/>
        }
    }
}
