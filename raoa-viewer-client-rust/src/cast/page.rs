//! The page "Chromecast": connect, steer the running presentation and see what was shown and what comes.

use super::{
    api::{self, CastError, CastState, QueueItem},
    send, seconds, set_seconds, use_cast_state, Entries, SendMode, Sent,
};
use crate::{
    components::{admin::AdminPage, image::Image},
    data::{storage::AlbumEntry, DataAccess},
};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonSize, ButtonVariant, Card, CardBody, CardTitle, ExpandableSection, Flex, FlexItem,
    SpaceItems, Stack,
    TextInput, TextInputType,
};
use std::{future::Future, rc::Rc};
use yew::{
    function_component, html, platform::spawn_local, use_context, use_effect_with, use_state, Callback, Html,
    MouseEvent, UseStateHandle,
};

/// How many entries before and after the shown one the list names.
const PAST: usize = 15;
const UPCOMING: usize = 50;

/// A cast command that is started later (the buttons only keep the function that makes it).
type CastFuture = std::pin::Pin<Box<dyn Future<Output = Result<(), CastError>>>>;

type Message = UseStateHandle<Option<Result<Sent, CastError>>>;

/// Runs a command and shows its error.
fn run(message: &Message, command: impl Future<Output = Result<(), CastError>> + 'static) {
    let message = message.clone();
    spawn_local(async move {
        if let Err(error) = command.await {
            message.set(Some(Err(error)));
        }
    });
}

fn row(item: &QueueItem, label: &str, message: &Message, controls: bool) -> Html {
    let id = item.item_id;
    let show = {
        let message = message.clone();
        Callback::from(move |_: MouseEvent| run(&message, api::jump_to(id)))
    };
    let remove = {
        let message = message.clone();
        Callback::from(move |_: MouseEvent| run(&message, api::remove(id)))
    };
    html! {
        <li class="cast-row" key={id}>
            <span class="cast-mark">{label.to_string()}</span>
            <span class="cast-name">{item.name.to_string()}{if item.video { " (Video)" } else { "" }}</span>
            if controls {
                <Button size={ButtonSize::Small} variant={ButtonVariant::Secondary} onclick={show} label="Zeigen"/>
                <Button size={ButtonSize::Small} variant={ButtonVariant::Plain} onclick={remove} label="Entfernen"/>
            }
        </li>
    }
}

fn queue(state: &CastState, message: &Message) -> Html {
    let Some(index) = state.current_index() else {
        return html! {
            <ul class="cast-list">
                {for state.items.iter().map(|item| row(item, "", message, true))}
            </ul>
        };
    };
    let past: Box<[&QueueItem]> = state.items[..index].iter().rev().take(PAST).collect();
    let upcoming: Box<[&QueueItem]> = state.items[index + 1..].iter().take(UPCOMING).collect();
    let hidden = state.items.len() - index - 1 - upcoming.len();
    html! {
        <>
            <h3 class="pf-v6-c-title pf-m-md">{"Zuletzt gezeigt"}</h3>
            if past.is_empty() {
                <p>{"Noch nichts."}</p>
            } else {
                <ul class="cast-list">{for past.iter().map(|item| row(item, "davor", message, true))}</ul>
            }
            <h3 class="pf-v6-c-title pf-m-md">{"Als Nächstes"}</h3>
            if upcoming.is_empty() {
                <p>{"Die Liste ist zu Ende, danach beginnt sie von vorn."}</p>
            } else {
                <ul class="cast-list">{for upcoming.iter().map(|item| row(item, "danach", message, true))}</ul>
            }
            if hidden > 0 {
                <p>{format!("… und {hidden} weitere.")}</p>
            }
        </>
    }
}

/// The photo that is on the screen now, with the buttons to steer.
#[function_component]
fn Now(props: &NowProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let entry = use_state(|| None::<AlbumEntry>);
    let key = props.item.as_ref().map(|i| (i.album.clone(), i.entry.clone()));
    {
        let (access, entry) = (access.clone(), entry.clone());
        use_effect_with(key, move |key| {
            entry.set(None);
            if let (Some(access), Some((album, id))) = (access, key.clone()) {
                spawn_local(async move {
                    if let Ok(found) = access.album_entry_data(&album, &id).await {
                        entry.set(found);
                    }
                });
            }
        });
    }
    let message = &props.message;
    let command = |f: fn() -> CastFuture| {
        let message = message.clone();
        Callback::from(move |_: MouseEvent| run(&message, f()))
    };
    let previous = command(|| Box::pin(api::previous()));
    let next = command(|| Box::pin(api::next()));
    let toggle = if props.paused {
        command(|| Box::pin(api::resume()))
    } else {
        command(|| Box::pin(api::pause()))
    };
    html! {
        <Stack gutter=true>
            <div class="cast-now">
                {match &*entry {
                    Some(entry) => html! {<Image entry={entry.clone()}/>},
                    None => html! {},
                }}
            </div>
            <div class="cast-name">
                <strong>{props.item.as_ref().map(|i| i.name.to_string()).unwrap_or_default()}</strong>
                {if props.item.as_ref().is_some_and(|i| i.video) { " (Video)" } else { "" }}
            </div>
            <Flex space_items={[SpaceItems::Small]}>
                <FlexItem><Button variant={ButtonVariant::Secondary} onclick={previous} label="Zurück"/></FlexItem>
                <FlexItem>
                    <Button variant={ButtonVariant::Primary} onclick={toggle}
                        label={if props.paused { "Fortsetzen" } else { "Pause" }}/>
                </FlexItem>
                <FlexItem><Button variant={ButtonVariant::Secondary} onclick={next} label="Weiter"/></FlexItem>
            </Flex>
        </Stack>
    }
}

#[derive(yew::Properties, PartialEq)]
struct NowProps {
    item: Option<QueueItem>,
    paused: bool,
    message: Message,
}

/// The photos collected with "Präsentation" in this browser, to send to the Chromecast.
#[function_component]
fn Collection(props: &CollectionProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let entries = use_state(Entries::default);
    let seconds_state = use_state(seconds);
    let busy = use_state(|| false);
    {
        let (access, entries) = (access.clone(), entries.clone());
        use_effect_with(access.is_some(), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    if let Ok(list) = access.diashow().await {
                        entries.set(list);
                    }
                });
            }
        });
    }
    let send_with = |mode: SendMode| {
        let (access, entries, message, busy) = (access.clone(), entries.clone(), props.message.clone(), busy.clone());
        Callback::from(move |_: MouseEvent| {
            let Some(access) = access.clone() else {
                return;
            };
            busy.set(true);
            // the first part of `send` (opening the device picker) runs here, inside the click
            let future = send(access, (*entries).clone(), mode);
            let (message, busy) = (message.clone(), busy.clone());
            spawn_local(async move {
                message.set(Some(future.await));
                busy.set(false);
            });
        })
    };
    let restart = send_with(SendMode::Replace { shuffle: true });
    let append = send_with(SendMode::Append);
    let next = send_with(SendMode::Next);
    let change_seconds = {
        let seconds_state = seconds_state.clone();
        Callback::from(move |text: String| {
            if let Ok(value) = text.trim().parse::<u32>() {
                set_seconds(value);
                seconds_state.set(super::seconds());
            }
        })
    };
    let none = entries.is_empty() || *busy;
    html! {
        <Stack gutter=true>
            <div>
                {if entries.is_empty() {
                    "Die Sammlung ist leer. Fotos kommen mit „Präsentation“ im Album oder in der Einzelansicht hinein.".to_string()
                } else {
                    format!("{} Medien in der Sammlung dieses Browsers.", entries.len())
                }}
            </div>
            <label class="cast-seconds">
                {"Sekunden pro Foto: "}
                <TextInput r#type={TextInputType::Number} value={seconds_state.to_string()} onchange={change_seconds}/>
            </label>
            <Flex space_items={[SpaceItems::Small]}>
                <FlexItem>
                    <Button variant={ButtonVariant::Primary} disabled={none} onclick={restart}
                        label="Neu starten (zufällige Reihenfolge)"/>
                </FlexItem>
                <FlexItem>
                    <Button variant={ButtonVariant::Secondary} disabled={none} onclick={next} label="Als Nächstes einfügen"/>
                </FlexItem>
                <FlexItem>
                    <Button variant={ButtonVariant::Secondary} disabled={none} onclick={append} label="Hinten anhängen"/>
                </FlexItem>
            </Flex>
        </Stack>
    }
}

#[derive(yew::Properties, PartialEq)]
struct CollectionProps {
    message: Message,
}

/// The presentation on a Chromecast.
#[derive(yew::Properties, PartialEq)]
struct DiagnosticsProps {
    state: CastState,
}

/// Everything that tells why the Cast does not work, to copy into a message.
#[function_component]
fn Diagnostics(props: &DiagnosticsProps) -> Html {
    let refresh = use_state(|| 0u32);
    // the text is read at every drawing: the state changes of the SDK draw the page again
    let _ = (*refresh, &props.state);
    let text = api::diagnostics();
    let again = {
        let refresh = refresh.clone();
        Callback::from(move |_: MouseEvent| refresh.set(*refresh + 1))
    };
    let copy = {
        let text = text.clone();
        Callback::from(move |_: MouseEvent| api::copy_text(&text))
    };
    html! {
        <Card>
            <CardTitle>{"Diagnose"}</CardTitle>
            <CardBody>
                <ExpandableSection toggle_text_hidden="Technische Angaben zeigen" toggle_text_expanded="Technische Angaben verbergen" initially_open=true>
                    <Stack gutter=true>
                        <div>{"Bei einem Fehler bitte diesen Text kopieren und mitschicken."}</div>
                        <Flex space_items={[SpaceItems::Small]}>
                            <FlexItem><Button variant={ButtonVariant::Secondary} onclick={copy} label="Kopieren"/></FlexItem>
                            <FlexItem><Button variant={ButtonVariant::Secondary} onclick={again} label="Aktualisieren"/></FlexItem>
                        </Flex>
                        <pre class="cast-diag">{text.to_string()}</pre>
                    </Stack>
                </ExpandableSection>
            </CardBody>
        </Card>
    }
}

#[function_component]
pub fn Cast() -> Html {
    let state = use_cast_state();
    let message: Message = use_state(|| None);
    let checked = use_state(|| false);
    {
        let checked = checked.clone();
        use_effect_with((), move |_| {
            spawn_local(async move {
                api::init().await;
                checked.set(true);
            });
        });
    }
    let choose = {
        let message = message.clone();
        Callback::from(move |_: MouseEvent| {
            // started inside the click, the device picker of the browser needs it
            let promise = api::start_session();
            let message = message.clone();
            spawn_local(async move {
                let result = match promise {
                    Ok(promise) => api::wait(promise).await,
                    Err(error) => Err(error),
                };
                match result {
                    // closing the picker is not an error worth showing
                    Err(CastError::Cancelled) | Ok(()) => {}
                    Err(error) => message.set(Some(Err(error))),
                }
            });
        })
    };
    let leave = Callback::from(|_: MouseEvent| api::disconnect(false));
    let stop = Callback::from(|_: MouseEvent| api::disconnect(true));
    let connection = if !*checked {
        html! {<p>{"Prüfe, ob dieser Browser zu einem Chromecast senden kann …"}</p>}
    } else if !state.available {
        let text = match &*state.problem {
            "blocked" => "Das Cast-Skript von Google konnte nicht geladen werden (Werbeblocker, Firewall oder kein Internet).",
            "timeout" => "Der Browser meldet nicht, ob er casten kann. Das passiert in Browsern ohne Cast-Unterstützung, nutze Chrome oder Edge.",
            other if other.starts_with("error") => other,
            other if other.starts_with("insecure") => "Die Seite ist nicht über https geöffnet: der Browser erlaubt Cast nur auf sicheren Seiten.",
            _ => "Dieser Browser kann nicht zu einem Chromecast senden. Das geht mit Chrome oder Edge.",
        };
        let detail = state.problem.split_once(": ").map(|(_, d)| d.to_string());
        html! {
            <Alert inline=true r#type={AlertType::Warning} title={text}>
                if let Some(detail) = detail { {format!("Meldung des Cast-SDK: {detail}")} }
            </Alert>
        }
    } else if !state.connected {
        html! {
            <Stack gutter=true>
                if !state.session_status.is_empty() {
                    <Alert inline=true r#type={AlertType::Warning}
                        title={format!("Die Verbindung zum Chromecast ist abgebrochen (Status: {}). Wähle den Chromecast erneut.", state.session_status)}/>
                }
                if &*state.devices == "NO_DEVICES_AVAILABLE" {
                    <Alert inline=true r#type={AlertType::Info}
                        title="Im Netz dieses Browsers wurde kein Chromecast gefunden. Browser und Chromecast müssen im selben Netz sein (kein Gastnetz, kein VPN). Die Suche läuft weiter."/>
                } else {
                    <div>{"Chromecast gefunden. Läuft dort schon eine Präsentation, übernimmst du sie."}</div>
                }
                <div><Button variant={ButtonVariant::Primary} onclick={choose} label="Chromecast wählen"/></div>
            </Stack>
        }
    } else {
        html! {
            <Stack gutter=true>
                <div>{format!("Verbunden mit {}.", if state.device_name.is_empty() { "dem Chromecast" } else { &state.device_name })}</div>
                if !state.last_error.is_empty() {
                    <Alert inline=true r#type={AlertType::Warning}
                        title={format!("Der Chromecast hat den letzten Befehl abgelehnt: {}. Vermutlich ist die Verbindung abgebrochen: Trennen und den Chromecast neu wählen.", state.last_error)}/>
                }
                if !state.idle_reason.is_empty() && &*state.idle_reason != "FINISHED" {
                    <Alert inline=true r#type={AlertType::Warning}
                        title={format!("Der Chromecast hat die Wiedergabe beendet (Grund: {}).", state.idle_reason)}/>
                }
                <Flex space_items={[SpaceItems::Small]}>
                    <FlexItem><Button variant={ButtonVariant::Secondary} onclick={leave} label="Trennen (die Präsentation läuft weiter)"/></FlexItem>
                    <FlexItem><Button variant={ButtonVariant::Danger} onclick={stop} label="Beenden"/></FlexItem>
                </Flex>
            </Stack>
        }
    };
    let shown = state.current_index().map(|i| state.items[i].clone());
    let status = match &*message {
        None => html! {},
        Some(Ok(sent)) => html! {<Alert inline=true r#type={AlertType::Success} title={sent.to_string()}/>},
        Some(Err(error)) => html! {<Alert inline=true r#type={AlertType::Danger} title={error.to_string()}/>},
    };
    html! {
        <AdminPage>
            {status}
            <Card><CardTitle>{"Chromecast"}</CardTitle><CardBody>{connection}</CardBody></Card>
            <Diagnostics state={(*state).clone()}/>
            if state.connected {
                <Card>
                    <CardTitle>{"Jetzt auf dem Bildschirm"}</CardTitle>
                    <CardBody>
                        if state.items.is_empty() {
                            <p>{"Es läuft keine Präsentation. Sende Fotos aus der Sammlung unten oder aus einem Album."}</p>
                        } else {
                            <Now item={shown.clone()} paused={state.is_paused()} message={message.clone()}/>
                        }
                    </CardBody>
                </Card>
                <Card>
                    <CardTitle>{"Fotos senden"}</CardTitle>
                    <CardBody><Collection message={message.clone()}/></CardBody>
                </Card>
                if !state.items.is_empty() {
                    <Card><CardTitle>{"Reihenfolge"}</CardTitle><CardBody>{queue(&state, &message)}</CardBody></Card>
                }
            }
        </AdminPage>
    }
}
