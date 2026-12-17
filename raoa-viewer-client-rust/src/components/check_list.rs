use patternfly_yew::prelude::{Checkbox, List, ListItem, ListType, SearchInput};
use std::{collections::HashSet, rc::Rc};
use yew::{function_component, html, html_nested, use_state, Callback, Html, Properties};

#[derive(Properties, PartialEq)]
pub struct CheckListProps {
    /// id and label
    pub items: Rc<[(Box<str>, Box<str>)]>,
    pub selected: Rc<HashSet<Box<str>>>,
    pub on_toggle: Callback<Box<str>>,
}

/// A list of check boxes with a search field, for the albums, groups or users of an administration page.
#[function_component]
pub fn CheckList(props: &CheckListProps) -> Html {
    let search = use_state(String::new);
    let onchange = {
        let search = search.clone();
        Callback::from(move |value: String| search.set(value))
    };
    let rows = props
        .items
        .iter()
        .filter(|(_, label)| search.is_empty() || label.to_lowercase().contains(search.to_lowercase().as_str()))
        .map(|(id, label)| {
            let onchange = {
                let (on_toggle, id) = (props.on_toggle.clone(), id.clone());
                Callback::from(move |_| on_toggle.emit(id.clone()))
            };
            html_nested! {
                <ListItem>
                    <Checkbox checked={props.selected.contains(id)} {onchange} label={label.to_string()}/>
                </ListItem>
            }
        });
    html! {
        <>
            <SearchInput aria_label="Suchen" placeholder="Suchen" value={(*search).clone()} {onchange}/>
            <List r#type={ListType::Plain}>{for rows}</List>
        </>
    }
}
