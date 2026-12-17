//! Small building blocks of the administration pages, made of `patternfly-yew` components.

use crate::data::{
    server_api::graphql::model::link_request_to_user::AuthenticationChangeError, DataAccessError,
};
use patternfly_yew::prelude::{Alert, AlertType, Avatar, AvatarSize, Flex, FlexItem, SpaceItems, Spinner, SpinnerSize, Stack};
use std::fmt::{self, Display};
use yew::{function_component, html, Html, Properties};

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
    RequestFailed { name: Box<str>, error: DataAccessError },
    RequestRemoved(Box<str>),
    RequestAssigned(Box<str>),
    LinkRefused(AuthenticationChangeError),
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
    let initials: String = props.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect();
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
