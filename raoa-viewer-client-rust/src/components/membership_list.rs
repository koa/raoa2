use crate::membership::{overlap, Period};
use chrono::{Local, NaiveDate};
use patternfly_yew::prelude::{
    Button, ButtonVariant, Checkbox, Flex, FlexItem, HelperText, HelperTextItem, List, ListItem, ListType,
    SearchInput, SpaceItems, TextInput, TextInputType,
};
use std::{collections::BTreeMap, rc::Rc};
use yew::{function_component, html, html_nested, use_state, Callback, Html, Properties};

#[derive(Properties, PartialEq)]
pub struct MembershipListProps {
    /// id and name of every group
    pub items: Rc<Vec<(String, String)>>,
    /// the time ranges per group; a group without an entry is no membership
    pub memberships: Rc<BTreeMap<String, Vec<Period>>>,
    /// the new ranges of a group, `None` when the user leaves it
    pub on_change: Callback<(String, Option<Vec<Period>>)>,
}

fn parse_day(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

fn format_day(day: Option<NaiveDate>) -> String {
    day.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// The groups of a user: a check box per group and, for a member, its time ranges (first and last day, empty is
/// open). A user can be in a group for several separate ranges.
#[function_component]
pub fn MembershipList(props: &MembershipListProps) -> Html {
    let search = use_state(String::new);
    let onsearch = {
        let search = search.clone();
        Callback::from(move |value: String| search.set(value))
    };
    let rows = props
        .items
        .iter()
        .filter(|(_, label)| search.is_empty() || label.to_lowercase().contains(search.to_lowercase().as_str()))
        .map(|(id, label)| {
            let periods = props.memberships.get(id);
            let on_change = props.on_change.clone();
            let toggle = {
                let (on_change, id) = (on_change.clone(), id.clone());
                Callback::from(move |state: patternfly_yew::prelude::CheckboxState| {
                    let member: bool = state.into();
                    on_change.emit((id.clone(), member.then(|| vec![Period::UNLIMITED])))
                })
            };
            let editor = periods.map(|periods| {
                let ranges = periods.iter().enumerate().map(|(index, period)| {
                    let change = |apply: fn(&mut Period, Option<NaiveDate>)| {
                        let (on_change, id, periods) = (on_change.clone(), id.clone(), periods.clone());
                        Callback::from(move |value: String| {
                            let mut periods = periods.clone();
                            apply(&mut periods[index], parse_day(&value));
                            on_change.emit((id.clone(), Some(periods)));
                        })
                    };
                    let remove = {
                        let (on_change, id, periods) = (on_change.clone(), id.clone(), periods.clone());
                        Callback::from(move |_| {
                            let mut periods = periods.clone();
                            periods.remove(index);
                            on_change.emit((id.clone(), (!periods.is_empty()).then_some(periods)));
                        })
                    };
                    let state = if period.is_valid() { patternfly_yew::prelude::InputState::Default } else { patternfly_yew::prelude::InputState::Error };
                    html_nested! {
                        <ListItem key={index}>
                            <Flex space_items={[SpaceItems::Small]}>
                                <FlexItem>{"von"}</FlexItem>
                                <FlexItem><TextInput r#type={TextInputType::Date} value={format_day(period.from)}
                                    {state} onchange={change(|p, v| p.from = v)}/></FlexItem>
                                <FlexItem>{"bis"}</FlexItem>
                                <FlexItem><TextInput r#type={TextInputType::Date} value={format_day(period.until)}
                                    {state} onchange={change(|p, v| p.until = v)}/></FlexItem>
                                <FlexItem><Button variant={ButtonVariant::InlineLink} onclick={remove} label="Entfernen"/></FlexItem>
                            </Flex>
                        </ListItem>
                    }
                });
                let add = {
                    let (on_change, id, periods) = (on_change.clone(), id.clone(), periods.clone());
                    Callback::from(move |_| {
                        let today = Local::now().date_naive();
                        let mut periods = periods.clone();
                        periods.push(Period { from: Some(today), until: Some(today) });
                        on_change.emit((id.clone(), Some(periods)));
                    })
                };
                html! {
                    <div class="pf-v6-u-ml-lg pf-v6-u-mb-md">
                        <List r#type={ListType::Plain}>{for ranges}</List>
                        if overlap(periods) {
                            <HelperText><HelperTextItem variant={patternfly_yew::prelude::HelperTextItemVariant::Warning}>
                                {"Die Zeiträume überschneiden sich und werden beim Speichern zusammengefasst."}
                            </HelperTextItem></HelperText>
                        }
                        if periods.iter().any(|p| !p.is_valid()) {
                            <HelperText><HelperTextItem variant={patternfly_yew::prelude::HelperTextItemVariant::Warning}>
                                {"Ein Zeitraum endet vor seinem Beginn und wird nicht gespeichert."}
                            </HelperTextItem></HelperText>
                        }
                        <Button variant={ButtonVariant::InlineLink} onclick={add} label="Zeitraum hinzufügen"/>
                    </div>
                }
            });
            html_nested! {
                <ListItem key={id.clone()}>
                    <Checkbox checked={periods.is_some()} onchange={toggle} label={label.clone()}/>
                    {editor}
                </ListItem>
            }
        });
    html! {
        <>
            <HelperText><HelperTextItem>{"Ohne Zeitraum gilt die Mitgliedschaft immer. Mit Zeiträumen gilt sie vom ersten bis zum letzten Tag (jeweils einschliesslich), auch in mehreren getrennten Zeiträumen."}</HelperTextItem></HelperText>
            <SearchInput aria_label="Suchen" placeholder="Suchen" value={(*search).clone()} onchange={onsearch}/>
            <List r#type={ListType::Plain}>{for rows}</List>
        </>
    }
}
