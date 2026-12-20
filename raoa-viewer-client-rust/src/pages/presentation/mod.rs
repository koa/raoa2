//! The second window for a beamer or a screen: shows the photos of the presentation one after the other.
//!
//! The photos are collected with "Präsentation" in the album and in the single view and live in IndexedDB of the
//! browser (store `diashow`). A window shows a random one of them every few seconds; the single view of another
//! window can show a photo at once ("Zeigen"), through a `BroadcastChannel`.

use crate::{
    components::image::find_target_length,
    data::{storage::EntryKey, DataAccess, MediaUrl},
};
use gloo::timers::callback::Timeout;
use std::{cell::Cell, rc::Rc, sync::Arc};
use tokio::sync::Mutex;
use wasm_bindgen::{closure::Closure, JsCast};
use web_sys::{BroadcastChannel, MessageEvent};
use yew::{html, platform::spawn_local, Callback, Component, Context, ContextHandle, Html, MouseEvent};

/// Name of the channel between the windows of one browser.
const CHANNEL: &str = "raoa-presentation";
/// Seconds a photo stays when nobody shows one.
const SECONDS: u32 = 5;
/// The photo is requested up to this edge length (pixels).
const MAX_LENGTH: u16 = 3200;

/// Asks every presentation window to show this photo now.
pub fn show(album_id: &str, entry_id: &str) {
    if let Ok(channel) = BroadcastChannel::new(CHANNEL) {
        let message = serde_json::json!({"album": album_id, "entry": entry_id}).to_string();
        let _ = channel.post_message(&message.into());
        channel.close();
    }
}

/// How long a presentation window counts as open after its last answer (ms).
const ALIVE_MILLIS: f64 = 5000.0;

/// Tells whether a presentation window is open in this browser: asks every 2 s ("ping") and hears the answer
/// ("alive") of the windows of `Presentation`. Dropping it stops asking.
pub struct PresentationWatch {
    channel: Option<BroadcastChannel>,
    _listener: Closure<dyn Fn(MessageEvent)>,
    _timer: gloo::timers::callback::Interval,
}

impl PresentationWatch {
    /// `on_change` gets `true` when a window answered and `false` when none did for a while.
    pub fn start(on_change: Callback<bool>) -> Self {
        let channel = BroadcastChannel::new(CHANNEL).ok();
        let seen = Rc::new(Cell::new(f64::NEG_INFINITY));
        let active = Rc::new(Cell::new(false));
        let listener = {
            let (seen, active, on_change) = (seen.clone(), active.clone(), on_change.clone());
            Closure::<dyn Fn(MessageEvent)>::new(move |event: MessageEvent| {
                if event.data().as_string().is_some_and(|m| is_alive(&m)) {
                    seen.set(js_sys::Date::now());
                    if !active.replace(true) {
                        on_change.emit(true);
                    }
                }
            })
        };
        if let Some(channel) = &channel {
            channel.set_onmessage(Some(listener.as_ref().unchecked_ref()));
            let _ = channel.post_message(&PING.into());
        }
        let timer = {
            let channel = channel.clone();
            gloo::timers::callback::Interval::new(2000, move || {
                if active.get() && js_sys::Date::now() - seen.get() > ALIVE_MILLIS {
                    active.set(false);
                    on_change.emit(false);
                }
                if let Some(channel) = &channel {
                    let _ = channel.post_message(&PING.into());
                }
            })
        };
        Self {
            channel,
            _listener: listener,
            _timer: timer,
        }
    }
}

impl Drop for PresentationWatch {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.set_onmessage(None);
            channel.close();
        }
    }
}

const PING: &str = r#"{"ping":true}"#;
const ALIVE: &str = r#"{"alive":true}"#;

fn is_alive(message: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(message)
        .ok()
        .is_some_and(|v| v.get("alive").and_then(|a| a.as_bool()) == Some(true))
}

fn is_ping(message: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(message)
        .ok()
        .is_some_and(|v| v.get("ping").and_then(|a| a.as_bool()) == Some(true))
}

fn parse(message: &str) -> Option<EntryKey> {
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    Some((
        value.get("album")?.as_str()?.into(),
        value.get("entry")?.as_str()?.into(),
    ))
}

/// Any entry except the shown one, or the shown one if it is the only one.
fn pick(list: &[EntryKey], exclude: Option<&EntryKey>) -> Option<EntryKey> {
    let candidates: Box<[_]> = list.iter().filter(|e| Some(*e) != exclude).collect();
    let pool: Box<[_]> = if candidates.is_empty() {
        list.iter().collect()
    } else {
        candidates
    };
    if pool.is_empty() {
        return None;
    }
    let index = ((js_sys::Math::random() * pool.len() as f64) as usize).min(pool.len() - 1);
    Some(pool[index].clone())
}

fn screen_length() -> u16 {
    let size = web_sys::window()
        .and_then(|w| w.screen().ok())
        .map(|s| s.width().unwrap_or(0).max(s.height().unwrap_or(0)))
        .unwrap_or(0);
    find_target_length((size.max(800) as u16).min(MAX_LENGTH))
}

fn toggle_fullscreen() {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if document.fullscreen_element().is_some() {
        document.exit_fullscreen();
    } else if let Some(root) = document.document_element() {
        let _ = root.request_fullscreen();
    }
}

pub enum PresentationMessage {
    /// a photo that another window shows
    Show(EntryKey),
    /// the pause is over and the list has a photo
    Next(EntryKey),
    /// the list had no photo: the number of tries so far
    Empty(u32),
    /// the picture of the shown photo (`None`: it could not be loaded)
    Loaded(Option<Arc<Mutex<MediaUrl>>>),
}

/// Listens on the channel of the windows: answers a "ping" and passes a photo that another window shows on.
/// Dropping it closes the channel.
struct ChannelListener {
    channel: Option<BroadcastChannel>,
    _listener: Closure<dyn Fn(MessageEvent)>,
}

impl ChannelListener {
    fn start(on_show: Callback<EntryKey>) -> Self {
        let channel = BroadcastChannel::new(CHANNEL).ok();
        let answer = channel.clone();
        let listener = Closure::<dyn Fn(MessageEvent)>::new(move |event: MessageEvent| {
            let Some(message) = event.data().as_string() else {
                return;
            };
            if is_ping(&message) {
                if let Some(answer) = &answer {
                    let _ = answer.post_message(&ALIVE.into());
                }
            } else if let Some(entry) = parse(&message) {
                on_show.emit(entry);
            }
        });
        if let Some(channel) = &channel {
            channel.set_onmessage(Some(listener.as_ref().unchecked_ref()));
        }
        Self {
            channel,
            _listener: listener,
        }
    }
}

impl Drop for ChannelListener {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.set_onmessage(None);
            channel.close();
        }
    }
}

pub struct Presentation {
    access: Option<Rc<DataAccess>>,
    _access: Option<ContextHandle<Rc<DataAccess>>>,
    current: Option<EntryKey>,
    // counts the tries without any photo, so that the timer starts again
    empty_tries: u32,
    image: Option<Arc<Mutex<MediaUrl>>>,
    failed: bool,
    _channel: ChannelListener,
    /// the pause before the next photo; replacing or dropping it cancels it
    timeout: Option<Timeout>,
    /// ends the loading of the picture that is no longer the shown one
    cancelled: Rc<Cell<bool>>,
}

impl Presentation {
    /// The next photo after the pause (at once at the start).
    fn schedule(&mut self, ctx: &Context<Self>) {
        let wait = if self.current.is_none() && self.empty_tries == 0 {
            0
        } else {
            SECONDS * 1000
        };
        let shown = self.current.clone();
        let tries = self.empty_tries;
        let link = ctx.link().clone();
        self.timeout = self.access.clone().map(|access| {
            Timeout::new(wait, move || {
                spawn_local(async move {
                    let list = access.diashow().await.unwrap_or_default();
                    match pick(&list, shown.as_ref()) {
                        Some(next) => link.send_message(PresentationMessage::Next(next)),
                        None => link.send_message(PresentationMessage::Empty(tries + 1)),
                    }
                });
            })
        });
    }

    /// The picture of the shown photo; the load of the one before is dropped.
    fn load_image(&mut self, ctx: &Context<Self>) {
        self.cancelled.set(true);
        self.cancelled = Rc::new(Cell::new(false));
        if let (Some(access), Some((album_id, entry_id))) = (self.access.clone(), self.current.clone()) {
            let cancelled = self.cancelled.clone();
            let link = ctx.link().clone();
            spawn_local(async move {
                let loaded = async {
                    let entry = access
                        .clone()
                        .album_entry_data(&album_id, &entry_id)
                        .await
                        .ok()
                        .flatten()?;
                    access.fetch_thumbnail(&entry, Some(screen_length())).await.ok()
                }
                .await;
                if !cancelled.get() {
                    link.send_message(PresentationMessage::Loaded(loaded));
                }
            });
        }
    }

    /// Another photo is shown: new pause, new picture.
    fn show(&mut self, ctx: &Context<Self>, entry: EntryKey) -> bool {
        if self.current.as_ref() == Some(&entry) {
            return false;
        }
        self.current = Some(entry);
        self.schedule(ctx);
        self.load_image(ctx);
        true
    }
}

impl Component for Presentation {
    type Message = PresentationMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let (access, handle) = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        let mut this = Self {
            access,
            _access: handle,
            current: None,
            empty_tries: 0,
            image: None,
            failed: false,
            _channel: ChannelListener::start(ctx.link().callback(PresentationMessage::Show)),
            timeout: None,
            cancelled: Rc::new(Cell::new(false)),
        };
        this.schedule(ctx);
        this
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            PresentationMessage::Show(entry) | PresentationMessage::Next(entry) => self.show(ctx, entry),
            PresentationMessage::Empty(tries) => {
                if self.empty_tries == tries {
                    return false;
                }
                self.empty_tries = tries;
                self.schedule(ctx);
                true
            }
            PresentationMessage::Loaded(loaded) => {
                self.failed = loaded.is_none();
                if loaded.is_some() {
                    self.image = loaded;
                }
                true
            }
        }
    }

    fn destroy(&mut self, _ctx: &Context<Self>) {
        self.cancelled.set(true);
        self.timeout = None;
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let ondblclick = ctx.link().batch_callback(|_: MouseEvent| {
            toggle_fullscreen();
            None::<PresentationMessage>
        });
        let content = match (&self.image, &self.current) {
            (Some(image), Some(_)) => {
                let src = image.blocking_lock().to_string();
                html!(<img {src} alt=""/>)
            }
            (_, None) => html! {
                <div class="presentation-hint">
                    <p>{"Kein Bild ausgewählt"}</p>
                    <p class="presentation-small">{"Fotos zur Präsentation hinzufügen: im Album „Auswählen“ und „Zur Präsentation“, oder in der Einzelansicht „Präsentation“. Doppelklick: Vollbild."}</p>
                </div>
            },
            _ => html! {},
        };
        let error = self
            .failed
            .then(|| html!(<div class="presentation-small">{"Das Bild konnte nicht geladen werden"}</div>));
        html! {
            <div class="presentation" {ondblclick}>
                {content}
                {error}
            </div>
        }
    }
}
