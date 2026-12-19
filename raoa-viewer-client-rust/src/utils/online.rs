//! Whether the browser thinks it has a network connection (`navigator.onLine` and the events `online`/`offline`).

use gloo::events::EventListener;
use yew::{html::Scope, Component};

pub fn is_online() -> bool {
    web_sys::window().map(|w| w.navigator().on_line()).unwrap_or(true)
}

/// Keeps the listeners of `online` and `offline` alive; a struct component keeps it in a field.
#[must_use = "the listeners end when the guard is dropped"]
pub struct OnlineGuard {
    _listeners: Option<(EventListener, EventListener)>,
}

/// Sends `map(true)` / `map(false)` to the component when the browser goes online or offline. The current state is
/// `is_online()` (read it in `create`).
pub fn listen_online<C: Component>(link: &Scope<C>, map: fn(bool) -> C::Message) -> OnlineGuard {
    let listeners = web_sys::window().map(|window| {
        let (on, off) = (link.clone(), link.clone());
        (
            EventListener::new(&window, "online", move |_| on.send_message(map(true))),
            EventListener::new(&window, "offline", move |_| off.send_message(map(false))),
        )
    });
    OnlineGuard { _listeners: listeners }
}
