use patternfly_yew::prelude::{Checkbox, List, ListItem, ListType, SearchInput};
use std::{collections::HashSet, rc::Rc};
use yew::{html, html_nested, Callback, Component, Context, Html, Properties};

#[derive(Properties, PartialEq)]
pub struct CheckListProps {
    /// id and label
    pub items: Rc<[(Box<str>, Box<str>)]>,
    pub selected: Rc<HashSet<Box<str>>>,
    pub on_toggle: Callback<Box<str>>,
}

pub enum CheckListMessage {
    Search(String),
}

/// A list of check boxes with a search field, for the albums, groups or users of an administration page.
pub struct CheckList {
    search: String,
}

impl Component for CheckList {
    type Message = CheckListMessage;
    type Properties = CheckListProps;

    fn create(_ctx: &Context<Self>) -> Self {
        Self { search: String::new() }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        let CheckListMessage::Search(value) = msg;
        self.search = value;
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let onchange = ctx.link().callback(CheckListMessage::Search);
        let rows = props
            .items
            .iter()
            .filter(|(_, label)| {
                self.search.is_empty() || label.to_lowercase().contains(self.search.to_lowercase().as_str())
            })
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
                <SearchInput aria_label="Suchen" placeholder="Suchen" value={self.search.clone()} {onchange}/>
                <List r#type={ListType::Plain}>{for rows}</List>
            </>
        }
    }
}
