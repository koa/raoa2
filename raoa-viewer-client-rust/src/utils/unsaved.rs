//! A warning before the user leaves a page with unsaved changes.
//!
//! A page reports its state with `<UnsavedGuard {changed}/>`. While it is set, a click on a link to another address asks
//! first, and closing or reloading the tab triggers the browser's own question. The back button of the browser cannot be
//! stopped from the page (the router has switched the page already), so it is not covered.

use gloo::events::{EventListener, EventListenerOptions};
use std::cell::Cell;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlAnchorElement, MouseEvent};
use yew::{html, Component, Context, Html, Properties};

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
        EventListenerOptions {
            passive: false,
            phase: gloo::events::EventListenerPhase::Capture,
        },
        |event| {
            if !is_dirty() || event.default_prevented() {
                return;
            }
            let Some(click) = event.dyn_ref::<MouseEvent>() else {
                return;
            };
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
        EventListenerOptions {
            passive: false,
            phase: gloo::events::EventListenerPhase::Bubble,
        },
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

#[derive(Properties, PartialEq)]
pub struct UnsavedGuardProps {
    pub changed: bool,
}

/// Renders nothing; while it is shown with `changed`, leaving the page asks first. The state is reset when it is
/// removed.
pub struct UnsavedGuard;

impl Component for UnsavedGuard {
    type Message = ();
    type Properties = UnsavedGuardProps;

    fn create(ctx: &Context<Self>) -> Self {
        install();
        DIRTY.with(|dirty| dirty.set(ctx.props().changed));
        Self
    }

    fn changed(&mut self, ctx: &Context<Self>, _old_props: &Self::Properties) -> bool {
        DIRTY.with(|dirty| dirty.set(ctx.props().changed));
        false
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        html! {}
    }

    fn destroy(&mut self, _ctx: &Context<Self>) {
        DIRTY.with(|dirty| dirty.set(false));
    }
}
