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
use yew::{html, html::Scope, Callback, Component, Context, ContextHandle, Html, Properties};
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
pub struct Event {
    veranstaltung: EventData,
    startlisten: Box<[List]>,
}
#[derive(Deserialize, Clone, PartialEq, Default)]
pub struct EventData {
    datum: Option<Box<str>>,
    ort: Option<Box<str>>,
}
#[derive(Deserialize, Clone, PartialEq, Default)]
pub struct List {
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
pub struct Row {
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
pub enum FnchError {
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

/// The answer of a load for the page with this key (the answer of an older key is dropped).
pub enum FnchMessage<T> {
    Loaded(String, Result<T, FnchError>),
}

/// What a page needs to load its data once the access is there: shows the spinner or the error meanwhile.
struct Remote<T> {
    access: Option<Rc<DataAccess>>,
    key: String,
    state: Option<Result<T, FnchError>>,
    _context: Option<ContextHandle<Rc<DataAccess>>>,
}

impl<T: 'static> Remote<T> {
    fn new<C: Component>(link: &Scope<C>) -> Self {
        let (access, handle) = match link.context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        Self {
            access,
            key: String::new(),
            state: None,
            _context: handle,
        }
    }

    /// Loads with `load` (again for another `key`); the spinner shows until the answer is there.
    fn start<C, F, Fut>(&mut self, link: &Scope<C>, key: String, load: F)
    where
        C: Component<Message = FnchMessage<T>>,
        F: FnOnce(Rc<DataAccess>) -> Fut + 'static,
        Fut: std::future::Future<Output = Result<T, FnchError>> + 'static,
    {
        self.key = key.clone();
        self.state = None;
        if let Some(access) = self.access.clone() {
            link.send_future(async move { FnchMessage::Loaded(key, load(access).await) });
        }
    }

    fn accept(&mut self, msg: FnchMessage<T>) -> bool {
        let FnchMessage::Loaded(key, result) = msg;
        if key != self.key {
            return false;
        }
        self.state = Some(result);
        true
    }

    fn data(&self) -> Result<&T, Html> {
        match &self.state {
            None => Err(html! {<Spinner/>}),
            Some(Err(e)) => Err(html! {<Alert r#type={AlertType::Danger} title={e.to_string()}/>}),
            Some(Ok(value)) => Ok(value),
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct EventProps {
    pub event: String,
}

/// The days and the start lists of a competition.
pub struct Competition {
    remote: Remote<Event>,
}

impl Competition {
    fn load(&mut self, ctx: &Context<Self>) {
        let event = ctx.props().event.clone();
        self.remote.start(ctx.link(), event.clone(), move |_| async move {
            get::<Event>(&format!("{BASE}/{event}.json")).await
        });
    }
}

impl Component for Competition {
    type Message = FnchMessage<Event>;
    type Properties = EventProps;

    fn create(ctx: &Context<Self>) -> Self {
        let mut this = Self {
            remote: Remote::new(ctx.link()),
        };
        this.load(ctx);
        this
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        if old_props.event != ctx.props().event {
            self.load(ctx);
        }
        true
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        self.remote.accept(msg)
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let data = match self.remote.data() {
            Ok(data) => data,
            Err(html) => return html! {<div class="pf-v6-u-p-md">{html}</div>},
        };
        let mut days: Vec<&str> = data
            .startlisten
            .iter()
            .filter(|l| l.hat_startzeiten)
            .map(|l| &*l.datum)
            .collect();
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
}

#[derive(Properties, PartialEq)]
pub struct DayProps {
    pub event: String,
    pub day: String,
}

/// All starts of a day in the order of the start time.
type DayRows = Vec<(Box<str>, Row, bool)>;

pub struct Day {
    remote: Remote<DayRows>,
}

impl Day {
    fn load(&mut self, ctx: &Context<Self>) {
        let (event, day) = (ctx.props().event.clone(), ctx.props().day.clone());
        self.remote
            .start(ctx.link(), format!("{event}/{day}"), move |access| async move {
                let known = known_riders(&access).await;
                let main: Event = get(&format!("{BASE}/{event}.json")).await?;
                let mut rows: DayRows = Vec::new();
                for list in main
                    .startlisten
                    .iter()
                    .filter(|l| *l.datum == *day && l.hat_startzeiten)
                {
                    let list: List = get(&format!("{BASE}/{event}.json?startliste_id={}", list.id)).await?;
                    for row in list
                        .zeilen
                        .into_vec()
                        .into_iter()
                        .filter(|r| &*r.typ == "starter" && !r.kein_start)
                    {
                        let is_known = row.reiter_id.is_some_and(|id| known.contains(&id));
                        rows.push((list.kategorie_text.clone(), row, is_known));
                    }
                }
                rows.sort_by(|a, b| a.1.startzeit.cmp(&b.1.startzeit));
                Ok(rows)
            });
    }
}

impl Component for Day {
    type Message = FnchMessage<DayRows>;
    type Properties = DayProps;

    fn create(ctx: &Context<Self>) -> Self {
        let mut this = Self {
            remote: Remote::new(ctx.link()),
        };
        this.load(ctx);
        this
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        if old_props.event != ctx.props().event || old_props.day != ctx.props().day {
            self.load(ctx);
        }
        true
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        self.remote.accept(msg)
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let data = self.remote.data();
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
}

#[derive(Properties, PartialEq)]
pub struct ListProps {
    pub event: String,
    pub list: String,
}

/// One start list.
type ListData = (List, HashSet<i64>);

pub struct Startlist {
    remote: Remote<ListData>,
}

impl Startlist {
    fn load(&mut self, ctx: &Context<Self>) {
        let (event, list) = (ctx.props().event.clone(), ctx.props().list.clone());
        self.remote
            .start(ctx.link(), format!("{event}/{list}"), move |access| async move {
                let known = known_riders(&access).await;
                let list: List = get(&format!("{BASE}/{event}.json?startliste_id={list}")).await?;
                Ok((list, known))
            });
    }
}

impl Component for Startlist {
    type Message = FnchMessage<ListData>;
    type Properties = ListProps;

    fn create(ctx: &Context<Self>) -> Self {
        let mut this = Self {
            remote: Remote::new(ctx.link()),
        };
        this.load(ctx);
        this
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        if old_props.event != ctx.props().event || old_props.list != ctx.props().list {
            self.load(ctx);
        }
        true
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        self.remote.accept(msg)
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        let data = self.remote.data();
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
}

/// The way from an album to the start lists of its competition (when the album has the competition id).
#[derive(Properties, PartialEq)]
pub struct FnchLinkProps {
    pub id: String,
}
pub struct FnchLink {
    access: Option<Rc<DataAccess>>,
    event: Option<String>,
    _context: Option<ContextHandle<Rc<DataAccess>>>,
}

pub enum FnchLinkMessage {
    /// the competition of the album with this id
    Event(String, Option<String>),
}

impl FnchLink {
    fn check(&self, ctx: &Context<Self>) {
        let Some(access) = self.access.clone() else { return };
        let id = ctx.props().id.clone();
        ctx.link().send_future_batch(async move {
            match access.album_data(&id).await {
                Ok(Some(album)) => vec![FnchLinkMessage::Event(id, album.fnch_album_id.map(|e| e.to_string()))],
                _ => Vec::new(),
            }
        });
    }
}

impl Component for FnchLink {
    type Message = FnchLinkMessage;
    type Properties = FnchLinkProps;

    fn create(ctx: &Context<Self>) -> Self {
        let (access, handle) = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        let this = Self {
            access,
            event: None,
            _context: handle,
        };
        this.check(ctx);
        this
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        if old_props.id != ctx.props().id {
            self.check(ctx);
        }
        true
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        let FnchLinkMessage::Event(id, event) = msg;
        if id != ctx.props().id || self.event == event {
            return false;
        }
        self.event = event;
        true
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        match &self.event {
            Some(event) => {
                let to = AppRoute::Fnch {
                    event: event.clone(),
                    page: FnchRoute::Overview,
                };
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
