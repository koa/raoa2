//! What decides which buttons make sense: a presentation window is open, a Chromecast is connected, the user may
//! change tags or the cover. The pages keep an [`Availability`] and feed it with the [`Change`]s of [`Sources`].

use crate::{
    data::{
        server_api::graphql::model::{user_permissions, UserPermissions},
        DataAccess,
    },
    pages::presentation::PresentationWatch,
};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};
use yew::{platform::spawn_local, Callback};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Availability {
    /// a presentation window of this browser is open
    pub presentation: bool,
    /// the browser is connected to a Chromecast
    pub cast: bool,
    /// the user is an editor: may change tags
    pub edit: bool,
    /// the user manages users: may change the cover of an album
    pub manage: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Presentation(bool),
    Cast(bool),
    Edit(bool),
    Manage(bool),
}

impl Availability {
    /// Applies the change; true if something is different now.
    pub fn apply(&mut self, change: Change) -> bool {
        let before = *self;
        match change {
            Change::Presentation(v) => self.presentation = v,
            Change::Cast(v) => self.cast = v,
            Change::Edit(v) => self.edit = v,
            Change::Manage(v) => self.manage = v,
        }
        *self != before
    }
}

/// The connections that report the changes; the page keeps them as long as it is open.
pub struct Sources {
    _presentation: PresentationWatch,
    _cast: Rc<RefCell<Option<crate::cast::api::Subscription>>>,
}

impl Sources {
    pub fn start(on_change: Callback<Change>, access: Option<Rc<DataAccess>>) -> Self {
        let presentation = PresentationWatch::start(on_change.reform(Change::Presentation));
        let cast: Rc<RefCell<Option<crate::cast::api::Subscription>>> = Default::default();
        {
            let (weak, on_change): (Weak<_>, _) = (Rc::downgrade(&cast), on_change.clone());
            spawn_local(async move {
                crate::cast::api::init().await;
                // the page may be gone while the SDK loads
                let Some(slot) = weak.upgrade() else { return };
                let usable = |state: crate::cast::api::CastState| state.available && state.connected;
                on_change.emit(Change::Cast(usable(crate::cast::api::state())));
                let report = on_change.clone();
                *slot.borrow_mut() = crate::cast::api::subscribe(move |state| report.emit(Change::Cast(usable(state))));
            });
        }
        if let Some(access) = access {
            spawn_local(async move {
                if let Ok(data) = access.graphql::<UserPermissions>(user_permissions::Variables {}).await {
                    let user = data.current_user;
                    on_change.emit(Change::Edit(user.as_ref().is_some_and(|u| u.can_edit.unwrap_or(false))));
                    on_change.emit(Change::Manage(
                        user.is_some_and(|u| u.can_manage_users.unwrap_or(false)),
                    ));
                }
            });
        }
        Self {
            _presentation: presentation,
            _cast: cast,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_only_real_changes() {
        let mut a = Availability::default();
        assert!(a.apply(Change::Cast(true)));
        assert!(!a.apply(Change::Cast(true)));
        assert!(a.apply(Change::Cast(false)));
        assert!(a.apply(Change::Edit(true)) && a.edit && !a.manage);
    }
}
