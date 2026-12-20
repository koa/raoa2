//! Live updates of the albums: the subscription `albumModified` of the server over a websocket
//! (protocol `graphql-transport-ws`). The browser cannot send a header with a websocket, so the token goes into
//! the parameters of `connection_init`. A lost connection is opened again after a pause.

use crate::data::DataAccess;
use serde::Deserialize;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
use wasm_bindgen::{closure::Closure, JsCast};
use web_sys::{CloseEvent, MessageEvent, WebSocket};
use yew::{
    platform::{spawn_local, time::sleep},
    Callback,
};

/// What happened to an album.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumEvent {
    pub id: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Added,
    Modified,
    Removed,
}

/// The server announces all albums as added at the start of a subscription (for this long, they are not news).
const INITIAL_LIST_MS: f64 = 8_000.0;
const PAUSE: Duration = Duration::from_secs(10);
const QUERY: &str = "subscription { albumModified { type id } }";

/// Keeps the connection while it lives; dropping it closes the socket.
pub struct LiveAlbums {
    alive: Rc<Cell<bool>>,
    socket: Rc<RefCell<Option<WebSocket>>>,
}

impl std::fmt::Debug for LiveAlbums {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LiveAlbums")
    }
}

impl Drop for LiveAlbums {
    fn drop(&mut self) {
        self.alive.set(false);
        if let Some(socket) = self.socket.borrow_mut().take() {
            let _ = socket.close();
        }
    }
}

impl LiveAlbums {
    pub fn start(access: Rc<DataAccess>, on_event: Callback<AlbumEvent>) -> Self {
        let alive = Rc::new(Cell::new(true));
        let socket = Rc::new(RefCell::new(None));
        let (task_alive, task_socket) = (alive.clone(), socket.clone());
        spawn_local(async move {
            while task_alive.get() {
                if let Some(token) = access.live_token().await {
                    let closed = connect(&token, &on_event, &task_socket);
                    if let Some(closed) = closed {
                        // wait until the connection ends
                        while !closed.get() && task_alive.get() {
                            sleep(Duration::from_secs(1)).await;
                        }
                    }
                }
                sleep(PAUSE).await;
            }
        });
        Self { alive, socket }
    }
}

#[derive(Deserialize)]
struct Message {
    #[serde(rename = "type")]
    kind: String,
    payload: Option<serde_json::Value>,
}

/// Parses a `next` message of the subscription.
fn event_of(text: &str) -> Option<AlbumEvent> {
    let message: Message = serde_json::from_str(text).ok()?;
    match message.kind.as_str() {
        "next" => {
            let event = message.payload?.get("data")?.get("albumModified")?.clone();
            let kind = match event.get("type")?.as_str()? {
                "ADDED" => Kind::Added,
                "MODIFIED" => Kind::Modified,
                "REMOVED" => Kind::Removed,
                _ => return None,
            };
            Some(AlbumEvent {
                id: event.get("id")?.as_str()?.to_string(),
                kind,
            })
        }
        _ => None,
    }
}

/// Opens the socket; the returned flag is set when it has closed.
fn connect(
    token: &str,
    on_event: &Callback<AlbumEvent>,
    slot: &Rc<RefCell<Option<WebSocket>>>,
) -> Option<Rc<Cell<bool>>> {
    let location = web_sys::window()?.location();
    let scheme = if location.protocol().ok()? == "https:" {
        "wss"
    } else {
        "ws"
    };
    let url = format!("{scheme}://{}/graphqlws", location.host().ok()?);
    let socket = WebSocket::new_with_str(&url, "graphql-transport-ws").ok()?;
    let closed = Rc::new(Cell::new(false));
    let opened_at = js_sys::Date::now();

    let init = serde_json::json!({"type": "connection_init", "payload": {"Token": token}}).to_string();
    let onopen = {
        let socket = socket.clone();
        Closure::<dyn Fn()>::new(move || {
            let _ = socket.send_with_str(&init);
        })
    };
    socket.set_onopen(Some(onopen.as_ref().unchecked_ref()));
    let onmessage = {
        let (socket, on_event) = (socket.clone(), on_event.clone());
        Closure::<dyn Fn(MessageEvent)>::new(move |message: MessageEvent| {
            let Some(text) = message.data().as_string() else { return };
            if text.contains("\"connection_ack\"") {
                let subscribe = serde_json::json!({"id": "1", "type": "subscribe", "payload": {"query": QUERY}});
                let _ = socket.send_with_str(&subscribe.to_string());
            } else if text.contains("\"ping\"") {
                let _ = socket.send_with_str("{\"type\":\"pong\"}");
            } else if let Some(event) = event_of(&text) {
                // right after the start the server lists every album as added: the client has just read them
                if event.kind == Kind::Added && js_sys::Date::now() - opened_at < INITIAL_LIST_MS {
                    return;
                }
                on_event.emit(event);
            }
        })
    };
    socket.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
    let onclose = {
        let closed = closed.clone();
        Closure::<dyn Fn(CloseEvent)>::new(move |_| closed.set(true))
    };
    socket.set_onclose(Some(onclose.as_ref().unchecked_ref()));
    // the closures live as long as the socket
    onopen.forget();
    onmessage.forget();
    onclose.forget();
    *slot.borrow_mut() = Some(socket);
    Some(closed)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn reads_the_events_of_the_subscription() {
        let text = r#"{"id":"1","type":"next","payload":{"data":{"albumModified":{"type":"MODIFIED","id":"a1"}}}}"#;
        assert_eq!(
            event_of(text),
            Some(AlbumEvent {
                id: "a1".into(),
                kind: Kind::Modified
            })
        );
        assert_eq!(event_of(r#"{"type":"connection_ack"}"#), None);
        assert_eq!(
            event_of(r#"{"type":"next","payload":{"data":{"albumModified":{"type":"X","id":"a"}}}}"#),
            None
        );
    }
}
