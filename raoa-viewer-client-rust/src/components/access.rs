//! "Zugang beantragen": a user who is signed in but unknown to the viewer asks the administrator for access.

use crate::data::{
    server_api::graphql::model::{
        access_state, request_access, AccessState, RequestAccess,
    },
    DataAccess,
};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Card, CardBody, CardTitle, Form, FormGroup, TextArea,
};
use std::rc::Rc;
use yew::{function_component, html, platform::spawn_local, use_context, use_effect_with, use_state, Callback, Html};

#[derive(Clone, PartialEq)]
enum State {
    Unknown,
    /// signed in, no request yet
    Signed,
    Requested,
}

/// Shows nothing for a user with access (or when not signed in), otherwise the request form or the waiting note.
#[function_component]
pub fn AccessCard() -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| State::Unknown);
    let reason = use_state(String::new);
    let error = use_state(|| None::<crate::data::DataAccessError>);
    let reload = use_state(|| 0u32);
    {
        let (access, state) = (access.clone(), state.clone());
        use_effect_with((access.is_some(), *reload), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    if let Ok(data) = access.graphql::<AccessState>(access_state::Variables {}).await {
                        state.set(match data.authentication_state {
                            access_state::AuthenticationState::AUTHENTICATED => State::Signed,
                            access_state::AuthenticationState::AUTHORIZATION_REQUESTED => State::Requested,
                            _ => State::Unknown,
                        });
                    }
                });
            }
        });
    }
    let send = {
        let (access, reason, error, reload) = (access.clone(), reason.clone(), error.clone(), reload.clone());
        Callback::from(move |_| {
            let Some(access) = access.clone() else {
                return;
            };
            let (reason, error, reload) = (reason.clone(), error.clone(), reload.clone());
            spawn_local(async move {
                let comment = Some((*reason).clone()).filter(|r| !r.trim().is_empty());
                match access.graphql::<RequestAccess>(request_access::Variables { reason: comment }).await {
                    Ok(_) => {
                        error.set(None);
                        reload.set(*reload + 1);
                    }
                    Err(e) => error.set(Some(e)),
                }
            });
        })
    };
    let on_reason = {
        let reason = reason.clone();
        Callback::from(move |value: String| reason.set(value))
    };
    match &*state {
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
                            <TextArea value={(*reason).clone()} onchange={on_reason}/>
                        </FormGroup>
                        {(*error).as_ref().map(|e| html! {<Alert inline=true r#type={AlertType::Danger} title={e.to_string()}/>})}
                        <div><Button variant={ButtonVariant::Primary} onclick={send} label="Zugang beantragen"/></div>
                    </Form>
                </CardBody>
            </Card>
        },
    }
}
