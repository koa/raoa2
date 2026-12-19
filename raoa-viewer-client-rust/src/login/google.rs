//! Sign-in with Google Identity Services: the Google button, which delivers the ID token.

use google_signin_client::{initialize, IdConfiguration};
use js_sys::{Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::HtmlElement;
use yew::Callback;

/// Renders the Google button into `container`; `on_token` gets the ID token after the user signed in.
pub fn mount_button(client_id: &str, container: HtmlElement, on_token: Callback<Box<str>>) {
    let mut configuration = IdConfiguration::new(client_id.to_string());
    configuration.set_callback(Box::new(move |response| {
        on_token.emit(response.credential().to_string().into_boxed_str());
    }));
    initialize(configuration);
    // the crate's button configuration has no `width`; without it the button is as wide as its text and
    // does not match the other sign-in buttons, so it is asked for the width of its container
    let width = f64::from(container.client_width().clamp(200, 400));
    let options = Object::new();
    for (key, value) in [
        ("type", JsValue::from_str("standard")),
        ("theme", JsValue::from_str("outline")),
        ("size", JsValue::from_str("large")),
        ("text", JsValue::from_str("signin_with")),
        ("logo_alignment", JsValue::from_str("left")),
        ("width", JsValue::from_f64(width)),
    ] {
        let _ = Reflect::set(&options, &JsValue::from_str(key), &value);
    }
    render(&container, &options);
}

/// `window.google.accounts.id.renderButton(container, options)`; nothing happens while the script is missing.
fn render(container: &HtmlElement, options: &Object) {
    let id = web_sys::window()
        .and_then(|window| Reflect::get(&window, &JsValue::from_str("google")).ok())
        .and_then(|google| Reflect::get(&google, &JsValue::from_str("accounts")).ok())
        .and_then(|accounts| Reflect::get(&accounts, &JsValue::from_str("id")).ok());
    let Some(id) = id.filter(|id| id.is_object()) else {
        return;
    };
    if let Ok(function) = Reflect::get(&id, &JsValue::from_str("renderButton")) {
        if let Some(function) = function.dyn_ref::<js_sys::Function>() {
            let _ = function.call2(&id, container, options);
        }
    }
}
