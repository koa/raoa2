//! A warning before the user leaves a page with unsaved changes.
//!
//! A page reports its state with `<UnsavedGuard {changed}/>` (a component, because the pages return early while loading). While it is set, a click on a link to another address asks
//! first, and closing or reloading the tab triggers the browser's own question. The back button of the browser cannot be
//! stopped from the page (the router has switched the page already), so it is not covered.

use gloo::events::{EventListener, EventListenerOptions};
use std::cell::Cell;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlAnchorElement, MouseEvent};
use yew::{function_component, html, hook, use_effect_with, Html, Properties};

thread_local! {
    static DIRTY: Cell<bool> = const { Cell::new(false) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

const QUESTION: &str = "Es gibt ungespeicherte Änderungen. Seite trotzdem verlassen?";

/// Whether the page that is shown has unsaved changes.
pub fn is_dirty() -> bool {
    DIRTY.with(Cell::get)
}

fn install() {
    if INSTALLED.with(|installed| installed.replace(true)) {
        return;
    }
    let Some(window) = web_sys::window() else { return };
    // capture phase: before the link of the router sees the click
    EventListener::new_with_options(
        &window,
        "click",
        EventListenerOptions { passive: false, phase: gloo::events::EventListenerPhase::Capture },
        |event| {
            if !is_dirty() || event.default_prevented() {
                return;
            }
            let Some(click) = event.dyn_ref::<MouseEvent>() else { return };
            if click.button() != 0 || click.ctrl_key() || click.meta_key() || click.shift_key() || click.alt_key() {
                return;
            }
            let Some(anchor) = event
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .and_then(|element| element.closest("a[href]").ok().flatten())
                .and_then(|a| a.dyn_into::<HtmlAnchorElement>().ok())
            else {
                return;
            };
            if !anchor.target().is_empty() && anchor.target() != "_self" || anchor.has_attribute("download") {
                return;
            }
            let here = web_sys::window().map(|w| w.location());
            if here.is_some_and(|l| l.href().ok().as_deref() == Some(anchor.href().as_str())) {
                return;
            }
            let leave = web_sys::window()
                .and_then(|w| w.confirm_with_message(QUESTION).ok())
                .unwrap_or(true);
            if !leave {
                event.prevent_default();
                event.stop_immediate_propagation();
            }
        },
    )
    .forget();
    EventListener::new_with_options(
        &window,
        "beforeunload",
        EventListenerOptions { passive: false, phase: gloo::events::EventListenerPhase::Bubble },
        |event: &Event| {
            if is_dirty() {
                event.prevent_default();
                // older browsers want a value
                let _ = js_sys::Reflect::set(event, &"returnValue".into(), &"".into());
            }
        },
    )
    .forget();
}

/// Reports whether the page has unsaved changes; reset when the page is left.
#[hook]
pub fn use_unsaved(changed: bool) {
    use_effect_with(changed, |changed| {
        install();
        DIRTY.with(|dirty| dirty.set(*changed));
        || DIRTY.with(|dirty| dirty.set(false))
    });
}

#[derive(Properties, PartialEq)]
pub struct UnsavedGuardProps {
    pub changed: bool,
}

/// Renders nothing; while it is shown with `changed`, leaving the page asks first.
#[function_component]
pub fn UnsavedGuard(props: &UnsavedGuardProps) -> Html {
    use_unsaved(props.changed);
    html! {}
}
