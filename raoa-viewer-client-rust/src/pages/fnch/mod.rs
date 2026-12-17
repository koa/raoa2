//! The start lists of a competition of Swiss Equestrian (`info.swiss-equestrian.ch`), read by the browser. Riders
//! that belong to a group of the viewer (label `fnch-competitor-id`) are highlighted.

use crate::{
    data::{
        server_api::graphql::model::{fnch_data, FnchData},
        DataAccess,
    },
    pages::app::routing::{AppRoute, FnchRoute},
};
use patternfly_yew::prelude::{Alert, AlertType, Card, CardBody, CardTitle, Spinner, Stack};
use serde::Deserialize;
use std::{collections::HashSet, rc::Rc};
use yew::{
    function_component, html, platform::spawn_local, use_context, use_effect_with, use_state, Html, Properties,
};
use yew_nested_router::components::Link;

/// A field that is `null` in the answer counts as empty (the service sends `null` for the fields of text rows).
fn null_default<'de, D: serde::Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// A day of the service (`2026-08-16`) in the language of the browser; the text itself if it is no date.
fn day_text(day: &str) -> String {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .map(crate::utils::locale::day_long)
        .unwrap_or_else(|_| day.to_string())
}

const BASE: &str = "https://info.swiss-equestrian.ch/startlisten";

#[derive(Deserialize, Clone, PartialEq, Default)]
struct Event {
    veranstaltung: EventData,
    startlisten: Box<[List]>,
}
#[derive(Deserialize, Clone, PartialEq, Default)]
struct EventData {
    datum: Option<Box<str>>,
    ort: Option<Box<str>>,
}
#[derive(Deserialize, Clone, PartialEq, Default)]
struct List {
    id: i64,
    #[serde(default, deserialize_with = "null_default")]
    nummer: Box<str>,
    #[serde(default, deserialize_with = "null_default")]
    datum: Box<str>,
    #[serde(default, deserialize_with = "null_default")]
    uhrzeit: Box<str>,
    #[serde(default, deserialize_with = "null_default")]
    programm_name: Box<str>,
    #[serde(default, deserialize_with = "null_default")]
    kategorie_text: Box<str>,
    #[serde(default, deserialize_with = "null_default")]
    hat_startzeiten: bool,
    #[serde(default)]
    zeilen: Box<[Row]>,
}
#[derive(Deserialize, Clone, PartialEq, Default)]
struct Row {
    #[serde(default, deserialize_with = "null_default")]
    typ: Box<str>,
    #[serde(default, deserialize_with = "null_default")]
    kein_start: bool,
    #[serde(default)]
    startzeit: Option<Box<str>>,
    #[serde(default)]
    startnummer: Option<i64>,
    #[serde(default)]
    reiter_id: Option<i64>,
    #[serde(default)]
    reiter_name: Option<Box<str>>,
    #[serde(default)]
    text: Option<Box<str>>,
}

/// Why the data of Swiss Equestrian could not be read. The text is made when it is shown.
#[derive(Debug, thiserror::Error)]
enum FnchError {
    #[error("Swiss Equestrian ist nicht erreichbar (keine Verbindung?)")]
    Unreachable,
    #[error("{0} von Swiss Equestrian")]
    Status(reqwest::StatusCode),
    #[error("{0}")]
    Unreadable(reqwest::Error),
}

async fn get<T: for<'de> Deserialize<'de>>(url: &str) -> Result<T, FnchError> {
    let response = reqwest::get(url).await.map_err(|_| FnchError::Unreachable)?;
    if !response.status().is_success() {
        return Err(FnchError::Status(response.status()));
    }
    response.json().await.map_err(FnchError::Unreadable)
}

/// The ids of the riders that belong to a group of the viewer; empty if the groups cannot be read.
async fn known_riders(access: &DataAccess) -> HashSet<i64> {
    access
        .graphql::<FnchData>(fnch_data::Variables {})
        .await
        .map(|data| {
            data.list_groups
                .iter()
                .flat_map(|g| g.labels.iter())
                .filter(|l| l.label_name == "fnch-competitor-id")
                .filter_map(|l| l.label_value.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

#[yew::hook]
/// Loads with `load` once the access is there; shows the spinner or the error meanwhile.
fn use_loaded<T: Clone + 'static, F, Fut>(key: String, load: F) -> Result<T, Html>
where
    F: FnOnce(Rc<DataAccess>) -> Fut + 'static,
    Fut: std::future::Future<Output = Result<T, FnchError>> + 'static,
{
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| None::<Result<T, FnchError>>);
    {
        let state = state.clone();
        use_effect_with((access.is_some(), key), move |_| {
            if let Some(access) = access {
                state.set(None);
                spawn_local(async move { state.set(Some(load(access).await)) });
            }
        });
    }
    match &*state {
        None => Err(html! {<Spinner/>}),
        Some(Err(e)) => Err(html! {<Alert r#type={AlertType::Danger} title={e.to_string()}/>}),
        Some(Ok(value)) => Ok(value.clone()),
    }
}

#[derive(Properties, PartialEq)]
pub struct EventProps {
    pub event: String,
}

/// The days and the start lists of a competition.
#[function_component]
pub fn Competition(props: &EventProps) -> Html {
    let event = props.event.clone();
    let data = use_loaded(event.clone(), move |_| async move { get::<Event>(&format!("{BASE}/{event}.json")).await });
    let data = match data {
        Ok(data) => data,
        Err(html) => return html! {<div class="pf-v6-u-p-md">{html}</div>},
    };
    let mut days: Vec<&str> = data.startlisten.iter().filter(|l| l.hat_startzeiten).map(|l| &*l.datum).collect();
    days.sort_unstable();
    days.dedup();
    let event = props.event.clone();
    html! {
        <div class="pf-v6-u-p-md"><Stack gutter=true>
            <h2>{format!("{} {}", data.veranstaltung.datum.clone().unwrap_or_default(), data.veranstaltung.ort.clone().unwrap_or_default())}</h2>
            {for days.into_iter().map(|day| {
                let to = AppRoute::Fnch { event: event.clone(), page: FnchRoute::Day { day: day.to_string() } };
                html! {<Card><CardTitle><Link<AppRoute> {to}>{day_text(day)}</Link<AppRoute>></CardTitle></Card>}
            })}
            {for data.startlisten.iter().map(|list| {
                let to = AppRoute::Fnch { event: event.clone(), page: FnchRoute::Startlist { list: list.id.to_string() } };
                html! {
                    <Card>
                        <CardTitle><Link<AppRoute> {to}>{list.nummer.to_string()}</Link<AppRoute>></CardTitle>
                        <CardBody>{format!("{} {}", list.programm_name, list.kategorie_text)}</CardBody>
                    </Card>
                }
            })}
        </Stack></div>
    }
}

#[derive(Properties, PartialEq)]
pub struct DayProps {
    pub event: String,
    pub day: String,
}

/// All starts of a day in the order of the start time.
#[function_component]
pub fn Day(props: &DayProps) -> Html {
    let (event, day) = (props.event.clone(), props.day.clone());
    let data = use_loaded(format!("{event}/{day}"), move |access| async move {
        let known = known_riders(&access).await;
        let main: Event = get(&format!("{BASE}/{event}.json")).await?;
        let mut rows: Vec<(Box<str>, Row, bool)> = Vec::new();
        for list in main.startlisten.iter().filter(|l| *l.datum == *day && l.hat_startzeiten) {
            let list: List = get(&format!("{BASE}/{event}.json?startliste_id={}", list.id)).await?;
            for row in list.zeilen.into_vec().into_iter().filter(|r| &*r.typ == "starter" && !r.kein_start) {
                let is_known = row.reiter_id.is_some_and(|id| known.contains(&id));
                rows.push((list.kategorie_text.clone(), row, is_known));
            }
        }
        rows.sort_by(|a, b| a.1.startzeit.cmp(&b.1.startzeit));
        Ok(rows)
    });
    let rows = match data {
        Ok(rows) => rows,
        Err(html) => return html! {<div class="pf-v6-u-p-md">{html}</div>},
    };
    html! {
        <div class="pf-v6-u-p-md">
            <h2>{day_text(&props.day)}</h2>
            <table class="fnch-table">
                <tbody>
                    {for rows.iter().map(|(category, row, known)| html! {
                        <tr class={if *known { "fnch-known" } else { "" }}>
                            <td>{row.startzeit.as_deref().unwrap_or_default().to_string()}</td>
                            <td class="number">{row.startnummer.map(|n| n.to_string()).unwrap_or_default()}</td>
                            <td>{category.to_string()}</td>
                            <td>{row.reiter_name.as_deref().unwrap_or_default().to_string()}</td>
                        </tr>
                    })}
                </tbody>
            </table>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct ListProps {
    pub event: String,
    pub list: String,
}

/// One start list.
#[function_component]
pub fn Startlist(props: &ListProps) -> Html {
    let (event, list) = (props.event.clone(), props.list.clone());
    let data = use_loaded(format!("{event}/{list}"), move |access| async move {
        let known = known_riders(&access).await;
        let list: List = get(&format!("{BASE}/{event}.json?startliste_id={list}")).await?;
        Ok((list, known))
    });
    let (list, known) = match data {
        Ok(data) => data,
        Err(html) => return html! {<div class="pf-v6-u-p-md">{html}</div>},
    };
    html! {
        <div class="pf-v6-u-p-md">
            <h2>{list.kategorie_text.to_string()}</h2>
            <table class="fnch-table">
                <thead><tr>
                    if list.hat_startzeiten {<th>{"Zeit"}</th>}
                    <th>{"Nummer"}</th><th>{"Starter"}</th>
                </tr></thead>
                <tbody>
                    {for list.zeilen.iter().map(|row| if &*row.typ == "starter" {
                        let is_known = row.reiter_id.is_some_and(|id| known.contains(&id));
                        html! {
                            <tr class={if is_known { "fnch-known" } else { "" }}>
                                if list.hat_startzeiten {<td>{row.startzeit.as_deref().unwrap_or_default().to_string()}</td>}
                                <td class="number">{row.startnummer.map(|n| n.to_string()).unwrap_or_default()}</td>
                                <td>{row.reiter_name.as_deref().unwrap_or_default().to_string()}</td>
                            </tr>
                        }
                    } else {
                        html! {<tr><td colspan="3">{row.text.as_deref().unwrap_or_default().to_string()}</td></tr>}
                    })}
                </tbody>
            </table>
        </div>
    }
}

/// The way from an album to the start lists of its competition (when the album has the competition id).
#[derive(Properties, PartialEq)]
pub struct FnchLinkProps {
    pub id: String,
}
#[function_component]
pub fn FnchLink(props: &FnchLinkProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let event = use_state(|| None::<String>);
    {
        let (event, id) = (event.clone(), props.id.clone());
        use_effect_with((access.is_some(), props.id.clone()), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    if let Ok(Some(album)) = access.album_data(&id).await {
                        event.set(album.fnch_album_id.map(|e| e.to_string()));
                    }
                });
            }
        });
    }
    match &*event {
        Some(event) => {
            let to = AppRoute::Fnch { event: event.clone(), page: FnchRoute::Overview };
            // the ranking is on the site of the federation (as in the classic client)
            let ranking = format!("https://info.fnch.ch/#/resultate/veranstaltungen/{event}");
            html! {
                <>
                    <Link<AppRoute> {to}>{"Startlisten"}</Link<AppRoute>>
                    <a class="pf-v6-u-ml-md" href={ranking} target="_blank" rel="noopener noreferrer">{"Rangliste"}</a>
                </>
            }
        }
        None => html! {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text rows of the real service carry `null` where starters have values.
    #[test]
    fn text_rows_with_null_fields() {
        let list: List = serde_json::from_str(
            r#"{"id":1,"nummer":"1","datum":"2026-08-13","uhrzeit":null,"programm_name":"P","kategorie_text":"K",
                "hat_startzeiten":false,"zeilen":[
                {"typ":"text","kein_start":null,"startnummer":null,"startzeit":null,"reiter_id":null,"text":"13.30 Uhr"},
                {"typ":"starter","kein_start":false,"startnummer":1,"startzeit":"--:--","reiter_id":257136,"reiter_name":"A B"}]}"#,
        )
        .unwrap();
        assert_eq!(list.zeilen.len(), 2);
        assert!(!list.zeilen[0].kein_start);
        assert_eq!(list.zeilen[1].reiter_id, Some(257136));
    }
}
