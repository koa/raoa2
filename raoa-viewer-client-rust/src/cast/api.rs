//! The connection to `window.raoaCast` (`assets/js/cast.js`), which wraps the Cast sender SDK of Google. The queue of
//! the presentation lives on the Chromecast; this page only steers it.

use js_sys::{Array, Function, Promise, Reflect};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, rc::Rc};
use thiserror::Error;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// Why a command to the Chromecast failed. The text is made when the error is shown.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CastError {
    #[error("Kein Browserfenster")]
    NoWindow,
    #[error("Die Chromecast-Anbindung ist nicht geladen")]
    NotLoaded,
    #[error("{0} fehlt in der Chromecast-Anbindung")]
    MissingFunction(&'static str),
    /// the user closed the device picker
    #[error("Abgebrochen")]
    Cancelled,
    #[error("Kein Chromecast verfügbar")]
    NoChromecast,
    #[error("Keines der Medien kann gezeigt werden (noch nicht verarbeitet).")]
    NothingShowable,
    /// the Cast SDK or the browser reports a problem; the text is theirs
    #[error("{0}")]
    Sdk(Box<str>),
    #[error("Die Medien konnten nicht gelesen werden: {0}")]
    Fetch(Box<str>),
    #[error("Die Liste der Medien ist nicht an den Chromecast zu schicken: {0}")]
    Encode(Box<str>),
}

/// One entry of the queue on the Chromecast.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub item_id: i64,
    pub album: Box<str>,
    pub entry: Box<str>,
    pub name: Box<str>,
    pub video: bool,
}

/// What the page knows about the Chromecast.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CastState {
    /// the Cast SDK is loaded and the browser can send (Chrome, Edge)
    pub available: bool,
    /// why the SDK is not usable: `unsupported`, `blocked` (script not loaded) or `timeout`; empty otherwise
    #[serde(default)]
    pub problem: Box<str>,
    /// `NO_DEVICES_AVAILABLE`, `NOT_CONNECTED`, `CONNECTING` or `CONNECTED`; empty without the SDK
    #[serde(default)]
    pub devices: Box<str>,
    pub connected: bool,
    /// `connected`, `disconnected` or `stopped`: the SDK hands out a session after its connection broke
    #[serde(default)]
    pub session_status: Box<str>,
    /// the text of the last command that the Chromecast refused; empty after one that worked
    #[serde(default)]
    pub last_error: Box<str>,
    /// why the receiver stopped playing (`ERROR`, `CANCELLED`, `INTERRUPTED`, `FINISHED`); empty while it plays
    #[serde(default)]
    pub idle_reason: Box<str>,
    pub device_name: Box<str>,
    /// `IDLE`, `PLAYING`, `PAUSED` or `BUFFERING`
    pub player_state: Box<str>,
    pub current_item_id: Option<i64>,
    pub items: Box<[QueueItem]>,
}

impl CastState {
    pub fn is_paused(&self) -> bool {
        &*self.player_state == "PAUSED"
    }
    /// Position of the shown item in the queue.
    pub fn current_index(&self) -> Option<usize> {
        let current = self.current_item_id?;
        self.items.iter().position(|i| i.item_id == current)
    }
}

/// A photo or video that is sent to the Chromecast.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CastItem {
    pub url: Box<str>,
    pub content_type: &'static str,
    pub album: Box<str>,
    pub entry: Box<str>,
    pub name: Box<str>,
    pub video: bool,
}

fn api() -> Result<JsValue, CastError> {
    let window = web_sys::window().ok_or(CastError::NoWindow)?;
    let api = Reflect::get(&window, &"raoaCast".into()).map_err(describe)?;
    if api.is_undefined() || api.is_null() {
        return Err(CastError::NotLoaded);
    }
    Ok(api)
}

/// The error of a JavaScript call; closing the device picker is told apart.
fn describe(error: JsValue) -> CastError {
    let text: Box<str> = match error.dyn_ref::<js_sys::Error>() {
        Some(error) => String::from(error.message()).into(),
        None => error.as_string().map(Box::from).unwrap_or_else(|| format!("{error:?}").into()),
    };
    if text.to_lowercase().contains("cancel") {
        CastError::Cancelled
    } else {
        CastError::Sdk(text)
    }
}

/// Calls `window.raoaCast[method](...args)`; a promise as result is awaited.
fn call_now(method: &'static str, args: &[JsValue]) -> Result<JsValue, CastError> {
    let api = api()?;
    let function: Function = Reflect::get(&api, &method.into())
        .map_err(describe)?
        .dyn_into()
        .map_err(|_| CastError::MissingFunction(method))?;
    let array = Array::new();
    for arg in args {
        array.push(arg);
    }
    function.apply(&api, &array).map_err(describe)
}

async fn call(method: &'static str, args: &[JsValue]) -> Result<JsValue, CastError> {
    let result = call_now(method, args)?;
    match result.dyn_into::<Promise>() {
        Ok(promise) => JsFuture::from(promise).await.map_err(describe),
        Err(value) => Ok(value),
    }
}

fn parse_state(value: JsValue) -> CastState {
    serde_wasm_bindgen::from_value(value).unwrap_or_default()
}

/// Loads the Cast SDK; false when the browser cannot send to a Chromecast.
pub async fn init() -> bool {
    call("init", &[]).await.ok().and_then(|v| v.as_bool()).unwrap_or(false)
}

/// A text with everything that helps to find out why the Cast does not work.
pub fn diagnostics() -> Box<str> {
    match call_now("diagnostics", &[]).map(|v| v.as_string()) {
        Ok(Some(text)) => text.into(),
        Ok(None) => "cast.js liefert keine Diagnose.".into(),
        Err(error) => error.to_string().into(),
    }
}

/// Puts a text on the clipboard.
pub fn copy_text(text: &str) {
    if let Some(window) = web_sys::window() {
        let clipboard = Reflect::get(&window.navigator(), &"clipboard".into()).unwrap_or(JsValue::UNDEFINED);
        if let Ok(write) = Reflect::get(&clipboard, &"writeText".into()).and_then(|f| f.dyn_into::<Function>()) {
            let _ = write.call1(&clipboard, &text.into());
        }
    }
}

pub fn state() -> CastState {
    call_now("state", &[]).map(parse_state).unwrap_or_default()
}

/// Opens the device picker of the browser. It has to be started inside the click that the user made, not after an
/// await, so the promise is returned to wait for later.
pub fn start_session() -> Result<Promise, CastError> {
    call_now("requestSession", &[])?.dyn_into::<Promise>().map_err(|_| CastError::NoChromecast)
}

/// A promise that resolves when a Chromecast is connected: at once if it is, otherwise after the user chose one.
/// Call it inside the click handler.
pub fn ensure_session() -> Result<Promise, CastError> {
    if state().connected {
        Ok(Promise::resolve(&JsValue::UNDEFINED))
    } else {
        start_session()
    }
}

pub async fn wait(promise: Promise) -> Result<(), CastError> {
    JsFuture::from(promise).await.map(|_| ()).map_err(describe)
}

fn items_value(items: &[CastItem]) -> Result<JsValue, CastError> {
    serde_wasm_bindgen::to_value(items).map_err(|e| CastError::Encode(e.to_string().into()))
}

/// Replaces the queue on the Chromecast and starts it.
pub async fn load(items: &[CastItem], seconds: u32, shuffle: bool) -> Result<(), CastError> {
    call("load", &[items_value(items)?, seconds.into(), shuffle.into()]).await.map(|_| ())
}

/// Adds items behind the shown one (`next`) or at the end of the queue.
pub async fn add(items: &[CastItem], seconds: u32, next: bool) -> Result<(), CastError> {
    call("add", &[items_value(items)?, seconds.into(), next.into()]).await.map(|_| ())
}

pub async fn next() -> Result<(), CastError> {
    call("next", &[]).await.map(|_| ())
}

pub async fn previous() -> Result<(), CastError> {
    call("previous", &[]).await.map(|_| ())
}

pub async fn pause() -> Result<(), CastError> {
    call("pause", &[]).await.map(|_| ())
}

pub async fn resume() -> Result<(), CastError> {
    call("resume", &[]).await.map(|_| ())
}

pub async fn jump_to(item_id: i64) -> Result<(), CastError> {
    call("jumpTo", &[(item_id as f64).into()]).await.map(|_| ())
}

pub async fn remove(item_id: i64) -> Result<(), CastError> {
    let ids = Array::of1(&(item_id as f64).into());
    call("remove", &[ids.into()]).await.map(|_| ())
}

/// Ends the connection of this browser; with `stop` the presentation on the Chromecast ends too.
pub fn disconnect(stop: bool) {
    let _ = call_now("disconnect", &[stop.into()]);
}

/// Keeps the listener subscribed; dropping it unsubscribes.
pub struct Subscription {
    unsubscribe: Option<Function>,
    _closure: Closure<dyn Fn(JsValue)>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(unsubscribe) = self.unsubscribe.take() {
            let _ = unsubscribe.call0(&JsValue::NULL);
        }
    }
}

/// `listener` gets the new state at every change of the Chromecast.
pub fn subscribe(listener: impl Fn(CastState) + 'static) -> Option<Subscription> {
    let closure = Closure::<dyn Fn(JsValue)>::new(move |value: JsValue| listener(parse_state(value)));
    let unsubscribe = call_now("subscribe", &[closure.as_ref().clone()]).ok()?.dyn_into::<Function>().ok();
    Some(Subscription { unsubscribe, _closure: closure })
}

/// The state while a page is open: the SDK is loaded when the hook starts.
pub type Shared = Rc<RefCell<Option<Subscription>>>;
