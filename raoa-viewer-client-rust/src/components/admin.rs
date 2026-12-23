//! Small building blocks of the administration pages, made of `patternfly-yew` components.

use crate::{
    data::{server_api::graphql::model::link_request_to_user::AuthenticationChangeError, DataAccess, DataAccessError},
    pages::app::routing::AppRoute,
};
use patternfly_yew::prelude::{
    Alert, AlertType, Avatar, AvatarSize, Flex, FlexItem, SpaceItems, Spinner, SpinnerSize, Stack,
};
use std::{
    cell::RefCell,
    fmt::{self, Display},
    rc::Rc,
};
use yew::{function_component, html, html::Scope, Callback, Component, ContextHandle, Html, Properties};
use yew_nested_router::prelude::RouterContext;

/// A message after an action ("Gespeichert", an error). Announced by screen readers. The text is made here, from
/// whatever the page keeps (an enum like `AdminNotice`).
pub fn notice(message: &impl Display) -> Html {
    html! {<Alert inline=true r#type={AlertType::Info} title={message.to_string()} live_region=true/>}
}

/// What an administration page tells after an action.
#[derive(Clone, Debug)]
pub enum AdminNotice {
    Saved,
    Deleted,
    GroupNotDeleted,
    Failed(DataAccessError),
    /// an action on the request of a person failed
    RequestFailed {
        name: Box<str>,
        error: DataAccessError,
    },
    RequestRemoved(Box<str>),
    RequestAssigned(Box<str>),
    LinkRefused(AuthenticationChangeError),
    /// the result of asking the external sources of an album at once: whether one of them has data now
    ResultsRefreshed(bool),
}

impl Display for AdminNotice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AdminNotice::Saved => f.write_str("Gespeichert"),
            AdminNotice::Deleted => f.write_str("Gelöscht"),
            AdminNotice::GroupNotDeleted => {
                f.write_str("Die Gruppe konnte nicht gelöscht werden (fehlende Berechtigung?)")
            }
            AdminNotice::Failed(error) => write!(f, "{error}"),
            AdminNotice::RequestFailed { name, error } => write!(f, "{name}: {error}"),
            AdminNotice::RequestRemoved(name) => write!(f, "Antrag von {name} entfernt"),
            AdminNotice::RequestAssigned(name) => write!(f, "Anmeldung von {name} zugeordnet"),
            AdminNotice::ResultsRefreshed(true) => f.write_str("Daten abgerufen"),
            AdminNotice::ResultsRefreshed(false) => f.write_str(
                "Die Quelle hat keine Daten geliefert: Label prüfen, oder die Veranstaltung ist dort noch nicht bekannt",
            ),
            AdminNotice::LinkRefused(code) => {
                use AuthenticationChangeError::*;
                f.write_str(match code {
                    NOT_ALLOWED => "Keine Berechtigung",
                    REQUEST_NOT_FOUND => "Der Antrag existiert nicht mehr",
                    USER_NOT_FOUND => "Der Benutzer existiert nicht",
                    ALREADY_ASSIGNED => "Diese Anmeldung gehört schon einem Benutzer",
                    NOT_ASSIGNED => "Die Anmeldung gehört nicht zu diesem Benutzer",
                    LAST_AUTHENTICATION => "Die letzte Anmeldung eines Benutzers bleibt",
                    Other(_) => "Unbekannter Fehler",
                })
            }
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct PersonRowProps {
    pub name: String,
    pub email: String,
    pub picture: Option<String>,
}

/// Picture (or the initials), name and e-mail address of a person.
#[function_component]
pub fn PersonRow(props: &PersonRowProps) -> Html {
    let initials: String = props
        .name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect();
    let avatar = match &props.picture {
        Some(src) => html! {<Avatar alt={props.name.clone()} src={src.clone()} size={AvatarSize::Large}/>},
        None => html! {<Avatar alt={props.name.clone()} initials={initials} size={AvatarSize::Large}/>},
    };
    html! {
        <Flex space_items={[SpaceItems::Medium]}>
            <FlexItem>{avatar}</FlexItem>
            <FlexItem>
                <strong>{props.name.clone()}</strong><br/>{props.email.clone()}
            </FlexItem>
        </Flex>
    }
}

#[derive(Properties, PartialEq)]
pub struct AdminPageProps {
    pub children: Html,
}

/// The content of an administration page: the parts below each other with a gap.
#[function_component]
pub fn AdminPage(props: &AdminPageProps) -> Html {
    html! {<div class="pf-v6-u-p-md pf-v6-u-w-100"><Stack gutter=true>{props.children.clone()}</Stack></div>}
}

/// A page that waits for its data.
pub fn loading(text: &str) -> Html {
    html! {<AdminPage><Spinner size={SpinnerSize::Md}/>{format!(" {text}")}</AdminPage>}
}

/// What an administration page (a struct component) takes from the contexts: the data access and the router. The
/// handles stay in the fields so that the router is kept up to date; a change of the router does not draw the page
/// again (it is only used to navigate).
pub struct AdminContext {
    access: Option<Rc<DataAccess>>,
    router: Rc<RefCell<Option<RouterContext<AppRoute>>>>,
    _access: Option<ContextHandle<Rc<DataAccess>>>,
    _router: Option<ContextHandle<RouterContext<AppRoute>>>,
}

impl AdminContext {
    pub fn new<C: Component>(link: &Scope<C>) -> Self {
        let (access, access_handle) = match link.context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        let router = Rc::new(RefCell::new(None));
        let keep = router.clone();
        let router_handle = match link
            .context::<RouterContext<AppRoute>>(Callback::from(move |next| *keep.borrow_mut() = Some(next)))
        {
            Some((current, handle)) => {
                *router.borrow_mut() = Some(current);
                Some(handle)
            }
            None => None,
        };
        Self {
            access,
            router,
            _access: access_handle,
            _router: router_handle,
        }
    }

    /// The data access; `None` outside of the provider.
    pub fn access(&self) -> Option<Rc<DataAccess>> {
        self.access.clone()
    }

    /// Opens another page (nothing happens without a router).
    pub fn navigate(&self, target: AppRoute) {
        if let Some(router) = &*self.router.borrow() {
            router.push(target);
        }
    }
}
