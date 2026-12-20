//! "Zugang beantragen": a user who is signed in but unknown to the viewer asks the administrator for access.

use crate::data::DataAccessError;
use crate::data::{
    server_api::graphql::model::{access_state, request_access, AccessState, RequestAccess},
    DataAccess,
};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Card, CardBody, CardTitle, Form, FormGroup, TextArea,
};
use std::rc::Rc;
use yew::{html, Callback, Component, Context, ContextHandle, Html};

#[derive(Clone, PartialEq)]
pub enum State {
    Unknown,
    /// signed in, no request yet
    Signed,
    Requested,
}

pub enum AccessCardMessage {
    Load,
    Loaded(State),
    Reason(String),
    Send,
    Sent(Result<(), DataAccessError>),
}

/// Shows nothing for a user with access (or when not signed in), otherwise the request form or the waiting note.
pub struct AccessCard {
    access: Option<Rc<DataAccess>>,
    state: State,
    reason: String,
    error: Option<DataAccessError>,
    _context: Option<ContextHandle<Rc<DataAccess>>>,
}

impl Component for AccessCard {
    type Message = AccessCardMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let (access, context) = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        ctx.link().send_message(AccessCardMessage::Load);
        Self {
            access,
            state: State::Unknown,
            reason: String::new(),
            error: None,
            _context: context,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            AccessCardMessage::Load => {
                if let Some(access) = self.access.clone() {
                    ctx.link().send_future_batch(async move {
                        match access.graphql::<AccessState>(access_state::Variables {}).await {
                            Ok(data) => vec![AccessCardMessage::Loaded(match data.authentication_state {
                                access_state::AuthenticationState::AUTHENTICATED => State::Signed,
                                access_state::AuthenticationState::AUTHORIZATION_REQUESTED => State::Requested,
                                _ => State::Unknown,
                            })],
                            Err(_) => Vec::new(),
                        }
                    });
                }
                false
            }
            AccessCardMessage::Loaded(state) => {
                self.state = state;
                true
            }
            AccessCardMessage::Reason(reason) => {
                self.reason = reason;
                true
            }
            AccessCardMessage::Send => {
                if let Some(access) = self.access.clone() {
                    let comment = Some(self.reason.clone()).filter(|r| !r.trim().is_empty());
                    ctx.link().send_future(async move {
                        AccessCardMessage::Sent(
                            access
                                .graphql::<RequestAccess>(request_access::Variables { reason: comment })
                                .await
                                .map(|_| ()),
                        )
                    });
                }
                false
            }
            AccessCardMessage::Sent(Ok(())) => {
                self.error = None;
                ctx.link().send_message(AccessCardMessage::Load);
                true
            }
            AccessCardMessage::Sent(Err(error)) => {
                self.error = Some(error);
                true
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let send = ctx.link().callback(|_| AccessCardMessage::Send);
        let on_reason = ctx.link().callback(AccessCardMessage::Reason);
        match &self.state {
            State::Unknown => html! {},
            State::Requested => html! {
                <Card>
                    <CardTitle>{"Zugang beantragt"}</CardTitle>
                    <CardBody>{"Du hast den Zugang beantragt. Sobald der Administrator dir die Fotos freigegeben hat, siehst du sie hier."}</CardBody>
                </Card>
            },
            State::Signed => html! {
                <Card>
                    <CardTitle>{"Zugang beantragen"}</CardTitle>
                    <CardBody>
                        <Form>
                            <p>{"Du bist angemeldet, aber noch nicht freigeschaltet. Mit dem Antrag werden dein Name, deine E-Mail-Adresse und dein Foto aus der Anmeldung an den Server übermittelt und dort gespeichert, damit der Administrator dir Fotos freigeben kann."}</p>
                            <FormGroup label="Nachricht an den Administrator (zum Beispiel dein Team)">
                                <TextArea value={self.reason.clone()} onchange={on_reason}/>
                            </FormGroup>
                            {self.error.as_ref().map(|e| html! {<Alert inline=true r#type={AlertType::Danger} title={e.to_string()}/>})}
                            <div><Button variant={ButtonVariant::Primary} onclick={send} label="Zugang beantragen"/></div>
                        </Form>
                    </CardBody>
                </Card>
            },
        }
    }
}
