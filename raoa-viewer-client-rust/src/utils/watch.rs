//! Building blocks for struct components that follow a `tokio::sync::watch` channel.

use std::{cell::Cell, rc::Rc};
use tokio::sync::watch;
use yew::{html::Scope, platform::spawn_local, Component};

/// Keeps a watch subscription alive; the task ends (at the next value of the channel) when the guard is dropped.
/// A struct component keeps it in a field, so it ends together with the component.
#[must_use = "the subscription ends when the guard is dropped"]
pub struct WatchGuard {
    active: Rc<Cell<bool>>,
}

impl Drop for WatchGuard {
    fn drop(&mut self) {
        self.active.set(false);
    }
}

/// Sends `map(value)` to the component each time the channel gets a new value. The value that is there now is not
/// sent: read it with `receiver.borrow().clone()` in `create`.
pub fn spawn_watch<C, T>(
    link: &Scope<C>,
    mut receiver: watch::Receiver<T>,
    map: impl Fn(T) -> C::Message + 'static,
) -> WatchGuard
where
    C: Component,
    T: Clone + 'static,
{
    let active = Rc::new(Cell::new(true));
    let flag = active.clone();
    let link = link.clone();
    spawn_local(async move {
        while receiver.changed().await.is_ok() && flag.get() {
            let value = receiver.borrow_and_update().clone();
            link.send_message(map(value));
        }
    });
    WatchGuard { active }
}
