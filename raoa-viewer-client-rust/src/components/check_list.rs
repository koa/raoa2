use std::{collections::HashSet, rc::Rc};
use yew::{function_component, html, use_state, Callback, Html, InputEvent, Properties, TargetCast};

#[derive(Properties, PartialEq)]
pub struct CheckListProps {
    /// id and label
    pub items: Rc<Vec<(String, String)>>,
    pub selected: Rc<HashSet<String>>,
    pub on_toggle: Callback<String>,
}

/// A list of check boxes with a search field, for the albums, groups or users of an administration page.
#[function_component]
pub fn CheckList(props: &CheckListProps) -> Html {
    let search = use_state(String::new);
    let oninput = {
        let search = search.clone();
        Callback::from(move |e: InputEvent| {
            search.set(e.target_unchecked_into::<web_sys::HtmlInputElement>().value().to_lowercase())
        })
    };
    let rows = props
        .items
        .iter()
        .filter(|(_, label)| search.is_empty() || label.to_lowercase().contains(search.as_str()))
        .map(|(id, label)| {
            let checked = props.selected.contains(id);
            let onchange = {
                let (on_toggle, id) = (props.on_toggle.clone(), id.clone());
                Callback::from(move |_| on_toggle.emit(id.clone()))
            };
            html! {
                <li key={id.clone()}>
                    <label class="check-row"><input type="checkbox" {checked} {onchange}/>{" "}{label.clone()}</label>
                </li>
            }
        });
    html! {
        <div class="check-list">
            <input type="search" placeholder="Suchen" {oninput} aria-label="Suchen"/>
            <ul>{for rows}</ul>
        </div>
    }
}
