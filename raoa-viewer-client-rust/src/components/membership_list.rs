use crate::membership::{overlap, Period};
use chrono::{Local, NaiveDate};
use std::{collections::BTreeMap, rc::Rc};
use web_sys::HtmlInputElement;
use yew::{function_component, html, use_state, Callback, Html, InputEvent, Properties, TargetCast};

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
    let oninput = {
        let search = search.clone();
        Callback::from(move |e: InputEvent| {
            search.set(e.target_unchecked_into::<HtmlInputElement>().value().to_lowercase())
        })
    };
    let rows = props
        .items
        .iter()
        .filter(|(_, label)| search.is_empty() || label.to_lowercase().contains(search.as_str()))
        .map(|(id, label)| {
            let periods = props.memberships.get(id);
            let on_change = props.on_change.clone();
            let toggle = {
                let (on_change, id, member) = (on_change.clone(), id.clone(), periods.is_some());
                Callback::from(move |_| on_change.emit((id.clone(), (!member).then(|| vec![Period::UNLIMITED]))))
            };
            let editor = periods.map(|periods| {
                let ranges = periods.iter().enumerate().map(|(index, period)| {
                    let change = |apply: fn(&mut Period, Option<NaiveDate>)| {
                        let (on_change, id, periods) = (on_change.clone(), id.clone(), periods.clone());
                        Callback::from(move |e: yew::Event| {
                            let value = parse_day(&e.target_unchecked_into::<HtmlInputElement>().value());
                            let mut periods = periods.clone();
                            apply(&mut periods[index], value);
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
                    html! {
                        <li class={if period.is_valid() {"period"} else {"period period-invalid"}} key={index}>
                            <label>{"von "}<input type="date" value={format_day(period.from)}
                                onchange={change(|p, v| p.from = v)} aria-label="Erster Tag"/></label>
                            <label>{" bis "}<input type="date" value={format_day(period.until)}
                                onchange={change(|p, v| p.until = v)} aria-label="Letzter Tag"/></label>
                            <button type="button" class="pf-v6-c-button pf-m-link pf-m-inline" onclick={remove}>
                                {"Entfernen"}</button>
                        </li>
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
                    <div class="periods">
                        <ul>{for ranges}</ul>
                        if overlap(periods) {
                            <p class="period-warning">{"Die Zeiträume überschneiden sich und werden beim Speichern zusammengefasst."}</p>
                        }
                        if periods.iter().any(|p| !p.is_valid()) {
                            <p class="period-warning">{"Ein Zeitraum endet vor seinem Beginn und wird nicht gespeichert."}</p>
                        }
                        <button type="button" class="pf-v6-c-button pf-m-link pf-m-inline" onclick={add}>
                            {"Zeitraum hinzufügen"}</button>
                    </div>
                }
            });
            html! {
                <li key={id.clone()}>
                    <label class="check-row"><input type="checkbox" checked={periods.is_some()} onchange={toggle}/>
                        {" "}{label.clone()}</label>
                    {editor}
                </li>
            }
        });
    html! {
        <div class="check-list membership-list">
            <p class="admin-hint">{"Ohne Zeitraum gilt die Mitgliedschaft immer. Mit Zeiträumen gilt sie vom ersten bis zum letzten Tag (jeweils einschliesslich), auch in mehreren getrennten Zeiträumen."}</p>
            <input type="search" placeholder="Suchen" {oninput} aria-label="Suchen"/>
            <ul>{for rows}</ul>
        </div>
    }
}
