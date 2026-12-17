//! Presentation on a Chromecast (Default Media Receiver): the queue of photos and videos runs on the Chromecast, also
//! when this browser is closed; every signed-in user in the same network can join the running session, add photos and
//! steer it. The signed links of the photos (`signedThumbnailUri`) carry the access; the Chromecast needs no login.
//!
//! `assets/js/cast.js` wraps the Cast sender SDK (Chrome and Edge only), `api` is the Rust side of it.

pub mod api;
mod items;
mod page;

pub use page::Cast;

use crate::data::{storage::EntryKey, DataAccess};
use api::{CastError, CastState};
use std::fmt;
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

/// Entries to send: album id and entry id.
pub type Entries = Box<[EntryKey]>;

pub fn entries_of<'a>(ids: impl IntoIterator<Item = (&'a str, &'a str)>) -> Entries {
    ids.into_iter().map(|(album, entry)| (album.into(), entry.into())).collect()
}

/// What a successful send did; the text is made when it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    pub mode: SendMode,
    pub count: usize,
    /// entries that are not processed yet and were left out
    pub missing: usize,
}

impl fmt::Display for Sent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.count;
        match self.mode {
            SendMode::Replace { .. } => write!(f, "Die Präsentation mit {n} Medien läuft auf dem Chromecast.")?,
            SendMode::Append => write!(f, "{n} Medien am Ende der Präsentation angehängt.")?,
            SendMode::Next => write!(f, "{n} Medien als Nächstes eingefügt.")?,
            SendMode::Now => write!(f, "Wird auf dem Chromecast gezeigt.")?,
        }
        if self.missing > 0 {
            write!(f, " {} Medien sind noch nicht verarbeitet und fehlen.", self.missing)?;
        }
        Ok(())
    }
}

/// Sends entries (album id, entry id) to the Chromecast; connects first when no Chromecast is connected.
///
/// Call it inside the click handler: the device picker of the browser opens only for a click.
pub fn send(
    access: Rc<DataAccess>,
    entries: Entries,
    mode: SendMode,
) -> impl std::future::Future<Output = Result<Sent, CastError>> {
    let ready = api::ensure_session();
    async move {
        api::wait(ready?).await?;
        let resolved = items::resolve(&access, &entries).await?;
        if resolved.items.is_empty() {
            return Err(CastError::NothingShowable);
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
        Ok(Sent { mode, count: resolved.items.len(), missing: resolved.missing })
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
