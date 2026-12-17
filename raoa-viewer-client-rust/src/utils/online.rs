//! Whether the browser thinks it has a network connection (`navigator.onLine` and the events `online`/`offline`).

use gloo::events::EventListener;
use yew::{hook, use_effect_with, use_state};

pub fn is_online() -> bool {
    web_sys::window().map(|w| w.navigator().on_line()).unwrap_or(true)
}

/// The current state; the component is drawn again when it changes.
#[hook]
pub fn use_online() -> bool {
    let online = use_state(is_online);
    {
        let online = online.clone();
        use_effect_with((), move |_| {
            let listeners = web_sys::window().map(|window| {
                let (on, off) = (online.clone(), online);
                (
                    EventListener::new(&window, "online", move |_| on.set(true)),
                    EventListener::new(&window, "offline", move |_| off.set(false)),
                )
            });
            move || drop(listeners)
        });
    }
    *online
}
