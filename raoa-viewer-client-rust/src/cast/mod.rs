//! Presentation on a Chromecast (Default Media Receiver): the queue of photos and videos runs on the Chromecast, also
//! when this browser is closed; every signed-in user in the same network can join the running session, add photos and
//! steer it. The signed links of the photos (`signedThumbnailUri`) carry the access; the Chromecast needs no login.
//!
//! `assets/js/cast.js` wraps the Cast sender SDK (Chrome and Edge only), `api` is the Rust side of it.

pub mod api;
mod items;
mod page;

pub use page::Cast;

use crate::data::DataAccess;
use api::CastState;
use gloo::storage::{LocalStorage, Storage};
use std::{cell::RefCell, rc::Rc};
use yew::{hook, platform::spawn_local, use_effect_with, use_state, UseStateHandle};

const SECONDS_KEY: &str = "raoa.cast.seconds";
/// How long a photo stays on the screen.
pub const DEFAULT_SECONDS: u32 = 8;

pub fn seconds() -> u32 {
    LocalStorage::get::<u32>(SECONDS_KEY).ok().filter(|s| (1..=3600).contains(s)).unwrap_or(DEFAULT_SECONDS)
}

pub fn set_seconds(seconds: u32) {
    let _ = LocalStorage::set(SECONDS_KEY, seconds.clamp(1, 3600));
}

/// What to do with the entries that are sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendMode {
    /// a new queue, started at once
    Replace { shuffle: bool },
    /// at the end of the queue
    Append,
    /// behind the shown item
    Next,
    /// behind the shown item, and show it at once
    Now,
}

/// Sends entries to the Chromecast; connects first when no Chromecast is connected.
///
/// Call it inside the click handler: the device picker of the browser opens only for a click. The answer is the
/// text for the user.
pub fn send(
    access: Rc<DataAccess>,
    entries: Vec<(String, String)>,
    mode: SendMode,
) -> impl std::future::Future<Output = Result<String, String>> {
    let ready = api::ensure_session();
    async move {
        api::wait(ready).await?;
        let resolved = items::resolve(&access, &entries).await?;
        if resolved.items.is_empty() {
            return Err("Keines der Medien kann gezeigt werden (noch nicht verarbeitet).".into());
        }
        let seconds = seconds();
        match mode {
            SendMode::Replace { shuffle } => api::load(&resolved.items, seconds, shuffle).await?,
            SendMode::Append => api::add(&resolved.items, seconds, false).await?,
            SendMode::Next => api::add(&resolved.items, seconds, true).await?,
            SendMode::Now => {
                // without a running queue `add` starts one with this item; otherwise move on to the new item
                let running = !api::state().items.is_empty();
                api::add(&resolved.items, seconds, true).await?;
                if running {
                    api::next().await?;
                }
            }
        }
        let mut text = match (mode, resolved.items.len()) {
            (SendMode::Replace { .. }, n) => format!("Die Präsentation mit {n} Medien läuft auf dem Chromecast."),
            (SendMode::Append, n) => format!("{n} Medien am Ende der Präsentation angehängt."),
            (SendMode::Next, n) => format!("{n} Medien als Nächstes eingefügt."),
            (SendMode::Now, _) => "Wird auf dem Chromecast gezeigt.".to_string(),
        };
        if resolved.missing > 0 {
            text.push_str(&format!(" {} Medien sind noch nicht verarbeitet und fehlen.", resolved.missing));
        }
        Ok(text)
    }
}

/// The state of the Chromecast; the page draws again at every change. Loads the Cast SDK.
#[hook]
pub fn use_cast_state() -> UseStateHandle<CastState> {
    let state = use_state(CastState::default);
    {
        let state = state.clone();
        use_effect_with((), move |_| {
            let subscription: api::Shared = Rc::new(RefCell::new(None));
            let keep = subscription.clone();
            spawn_local(async move {
                let usable = api::init().await;
                // also when it failed: the state says why
                state.set(api::state());
                if usable {
                    let handle = state.clone();
                    *keep.borrow_mut() = api::subscribe(move |new| handle.set(new));
                }
            });
            move || {
                subscription.borrow_mut().take();
            }
        });
    }
    state
}
