use crate::{
    data::server_api::graphql::model::admin_update_credentials,
    membership::{normalize, overlap, Period},
};
use chrono::{Local, NaiveDate};
use patternfly_yew::prelude::{
    Button, ButtonVariant, Checkbox, Flex, FlexItem, HelperText, HelperTextItem, List, ListItem, ListType, SearchInput,
    SpaceItems, TextInput, TextInputType,
};
use std::{collections::BTreeMap, rc::Rc};
use yew::{html, html_nested, Callback, Component, Context, Html, Properties};

#[derive(Properties, PartialEq)]
pub struct MembershipListProps {
    /// id and name of every group
    pub items: Rc<[(Box<str>, Box<str>)]>,
    /// the time ranges per group; a group without an entry is no membership
    pub memberships: Rc<BTreeMap<String, Vec<Period>>>,
    /// the new ranges of a group, `None` when the user leaves it
    pub on_change: Callback<(String, Option<Vec<Period>>)>,
}

/// The ranges of the memberships per key (group or user), separate ranges of one key together.
pub fn memberships(found: impl Iterator<Item = (String, Period)>) -> BTreeMap<String, Vec<Period>> {
    let mut result: BTreeMap<String, Vec<Period>> = BTreeMap::new();
    for (key, period) in found {
        result.entry(key).or_default().push(period);
    }
    result.values_mut().for_each(|periods| *periods = normalize(periods));
    result
}

/// The changes of the memberships as updates of the server. `ids` gives user id and group id for a key of the maps.
/// A key with changed ranges is removed completely and added again with the new ranges.
pub fn membership_updates(
    before: &BTreeMap<String, Vec<Period>>,
    after: &BTreeMap<String, Vec<Period>>,
    ids: impl Fn(&str) -> (String, String),
) -> Vec<admin_update_credentials::SingleGroupMembershipUpdate> {
    let mut updates = Vec::new();
    let keys: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for key in keys {
        let old = before.get(key).map(|p| normalize(p)).unwrap_or_default();
        let new = after.get(key).map(|p| normalize(p)).unwrap_or_default();
        if old == new {
            continue;
        }
        let (user_id, group_id) = ids(key);
        let update = |from, until, is_member| admin_update_credentials::SingleGroupMembershipUpdate {
            user_id: user_id.clone(),
            group_id: group_id.clone(),
            from,
            until,
            is_member,
        };
        if !old.is_empty() {
            updates.push(update(None, None, false));
        }
        for period in new {
            let (from, until) = period.to_instants();
            updates.push(update(from.map(Into::into), until.map(Into::into), true));
        }
    }
    updates
}

fn parse_day(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

fn format_day(day: Option<NaiveDate>) -> String {
    day.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// The groups of a user: a check box per group and, for a member, its time ranges (first and last day, empty is
/// open). A user can be in a group for several separate ranges.
pub struct MembershipList {
    /// the text of the search field as typed
    search: String,
}

pub enum MembershipListMessage {
    Search(String),
}

impl Component for MembershipList {
    type Message = MembershipListMessage;
    type Properties = MembershipListProps;

    fn create(_ctx: &Context<Self>) -> Self {
        Self { search: String::new() }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        let MembershipListMessage::Search(search) = msg;
        self.search = search;
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let search = &self.search;
        let onsearch = ctx.link().callback(MembershipListMessage::Search);
        let rows = props
        .items
        .iter()
        .filter(|(_, label)| search.is_empty() || label.to_lowercase().contains(search.to_lowercase().as_str()))
        .map(|(id, label)| {
            let id: String = id.to_string();
            let periods = props.memberships.get(&id);
            let on_change = props.on_change.clone();
            let toggle = {
                let (on_change, id) = (on_change.clone(), id.clone());
                Callback::from(move |state: patternfly_yew::prelude::CheckboxState| {
                    let member: bool = state.into();
                    on_change.emit((id.clone(), member.then(|| vec![Period::UNLIMITED])))
                })
            };
            let editor = periods.map(|periods| {
                let unlimited = periods.len() == 1 && periods[0] == Period::UNLIMITED;
                let toggle_unlimited = {
                    let (on_change, id) = (on_change.clone(), id.clone());
                    Callback::from(move |state: patternfly_yew::prelude::CheckboxState| {
                        let unlimited: bool = state.into();
                        let periods = if unlimited {
                            vec![Period::UNLIMITED]
                        } else {
                            // from today on, without an end: the user changes it from there
                            vec![Period { from: Some(Local::now().date_naive()), until: None }]
                        };
                        on_change.emit((id.clone(), Some(periods)));
                    })
                };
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
                            // without a range the membership is unlimited (leaving the group is the check box of the group)
                            if periods.is_empty() {
                                periods.push(Period::UNLIMITED);
                            }
                            on_change.emit((id.clone(), Some(periods)));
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
                        <Checkbox checked={unlimited} onchange={toggle_unlimited} label="Unbegrenzt"/>
                        if !unlimited {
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
                        }
                    </div>
                }
            });
            html_nested! {
                <ListItem key={id.clone()}>
                    <Checkbox checked={periods.is_some()} onchange={toggle} label={label.to_string()}/>
                    {editor}
                </ListItem>
            }
        });
        html! {
            <>
                <HelperText><HelperTextItem>{"Unbegrenzt gilt die Mitgliedschaft immer. Mit Zeiträumen gilt sie vom ersten bis zum letzten Tag (jeweils einschliesslich), auch in mehreren getrennten Zeiträumen."}</HelperTextItem></HelperText>
                <SearchInput aria_label="Suchen" placeholder="Suchen" value={search.clone()} onchange={onsearch}/>
                <List r#type={ListType::Plain}>{for rows}</List>
            </>
        }
    }
}
