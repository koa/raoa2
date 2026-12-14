//! Small building blocks of the administration pages, made of `patternfly-yew` components.

use patternfly_yew::prelude::{Alert, AlertType, Avatar, AvatarSize, Flex, FlexItem, SpaceItems, Spinner, SpinnerSize, Stack};
use yew::{function_component, html, Html, Properties};

/// A message after an action ("Gespeichert", an error). Announced by screen readers.
pub fn notice(text: String) -> Html {
    html! {<Alert inline=true r#type={AlertType::Info} title={text} live_region=true/>}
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
