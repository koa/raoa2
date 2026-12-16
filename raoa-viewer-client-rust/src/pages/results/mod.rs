//! The results of a driving competition (timescoring) of an album, read from the album by the viewer (see
//! `TimescoringService`). Drivers of a group with the label `timescoring-name` are highlighted.

pub mod model;

use crate::{
    data::{
        server_api::graphql::model::{fnch_data, timescoring, FnchData, Timescoring},
        DataAccess,
    },
    pages::{
        admin::{album_manage::TIMESCORING_EVENT, groups::TIMESCORING_NAME},
        app::routing::{AlbumRoute, AppRoute},
    },
    utils::locale::date_time,
};
use model::{known_names, normalize, parse, Class, Results, Score, Starter};
use patternfly_yew::prelude::{Alert, AlertType, Flex, FlexItem, Label, Spinner, SpaceItems, Stack};
use std::rc::Rc;
use yew::{
    function_component, html, html_nested, platform::spawn_local, use_context, use_effect_with, use_state, Html,
    Properties,
};
use yew_nested_router::components::Link;

#[derive(Properties, PartialEq)]
pub struct ResultsProps {
    pub id: String,
    pub class: Option<String>,
}

struct Loaded {
    name: String,
    results: Option<Results>,
    known: Vec<Vec<String>>,
}

async fn load(access: &DataAccess, id: &str) -> Result<Loaded, String> {
    let album = access
        .graphql::<Timescoring>(timescoring::Variables { album_id: id.to_string() })
        .await
        .map_err(|e| e.to_string())?
        .album_by_id
        .ok_or("Album nicht gefunden")?;
    let results = match album.timescoring {
        Some(json) => Some(parse(&json)?),
        None => None,
    };
    let known = access
        .graphql::<FnchData>(fnch_data::Variables {})
        .await
        .map(|data| {
            data.list_groups
                .iter()
                .flat_map(|g| g.labels.iter())
                .filter(|l| l.label_name == TIMESCORING_NAME)
                .flat_map(|l| known_names(&l.label_value))
                .collect()
        })
        .unwrap_or_default();
    Ok(Loaded { name: album.name.unwrap_or_default(), results, known })
}

/// `43.92 (3.)`; the status instead of the place if the driver did not finish.
fn cell(score: &Option<Score>) -> String {
    match score {
        None => String::new(),
        Some(Score { status: Some(status), points, .. }) => {
            if points.is_empty() { status.clone() } else { format!("{points} ({status})") }
        }
        Some(Score { points, place: Some(place), .. }) => format!("{points} ({place}.)"),
        Some(Score { points, .. }) => points.clone(),
    }
}

fn row(starter: &Starter, show: (bool, bool, bool), known: &[Vec<String>]) -> Html {
    let is_known = known.contains(&normalize(&starter.name));
    let place = starter
        .total
        .as_ref()
        .map(|t| match (&t.status, t.place) {
            (Some(status), _) => status.clone(),
            (None, Some(place)) => format!("{place}."),
            _ => String::new(),
        })
        .unwrap_or_default();
    html! {
        <tr class={if is_known { "fnch-known" } else { "" }} key={starter.number.clone()}>
            <td class="number">{place}</td>
            <td class="number hide-small">{starter.number.clone()}</td>
            <td>{starter.name.trim_start_matches('*').to_string()}</td>
            <td class="number"><strong>{starter.total.as_ref().map(|t| t.points.clone()).unwrap_or_default()}</strong></td>
            <td class="hide-small">{starter.country.clone()}</td>
            <td class="hide-small">{starter.horses.clone()}</td>
            {if show.0 { html! {<td class="number">{cell(&starter.dressage)}</td>} } else { html! {} }}
            {if show.1 { html! {<td class="number">{cell(&starter.marathon)}</td>} } else { html! {} }}
            {if show.2 { html! {<td class="number">{cell(&starter.cones)}</td>} } else { html! {} }}
        </tr>
    }
}

fn table(results: &Results, class: &Class, known: &[Vec<String>]) -> Html {
    let show = (results.has_dressage(), results.has_marathon(), results.has_cones());
    html! {
        <div class="fnch-scroll"><table class="fnch-table">
            <thead><tr>
                <th>{"Rang"}</th><th class="hide-small">{"Nr."}</th><th>{"Name"}</th><th>{"Gesamt"}</th><th class="hide-small">{"Land"}</th><th class="hide-small">{"Pferde"}</th>
                {if show.0 { html! {<th>{"Dressur"}</th>} } else { html! {} }}
                {if show.1 { html! {<th>{"Marathon"}</th>} } else { html! {} }}
                {if show.2 { html! {<th>{"Hindernisse"}</th>} } else { html! {} }}
            </tr></thead>
            <tbody>{for class.starters.iter().map(|s| row(s, show, known))}</tbody>
        </table></div>
    }
}

/// The results of the album, one class at a time (`?class=` in the address).
#[function_component]
pub fn AlbumResults(props: &ResultsProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| None::<Result<Rc<Loaded>, String>>);
    {
        let (access, state, id) = (access.clone(), state.clone(), props.id.clone());
        use_effect_with((access.is_some(), props.id.clone()), move |_| {
            if let Some(access) = access {
                spawn_local(async move { state.set(Some(load(&access, &id).await.map(Rc::new))) });
            }
        });
    }
    let loaded = match &*state {
        None => return html! {<div class="pf-v6-u-p-md"><Spinner/></div>},
        Some(Err(e)) => {
            return html! {<div class="pf-v6-u-p-md"><Alert r#type={AlertType::Danger} title={e.clone()}/></div>}
        }
        Some(Ok(loaded)) => loaded.clone(),
    };
    let Some(results) = &loaded.results else {
        return html! {<div class="pf-v6-u-p-md">{format!(
            "Für das Album „{}“ sind keine Ergebnisse hinterlegt (Label „{TIMESCORING_EVENT}“ in den Albumeinstellungen).",
            loaded.name
        )}</div>};
    };
    let selected = props
        .class
        .as_ref()
        .and_then(|name| results.classes.iter().find(|c| &c.name == name))
        .or_else(|| results.classes.first());
    let chips = results.classes.iter().map(|class| {
        let to = AppRoute::Album {
            id: props.id.clone(),
            view: AlbumRoute::Results { class: Some(class.name.clone()) },
        };
        let active = selected.is_some_and(|s| s.name == class.name);
        html_nested! {
            <FlexItem>
                <Link<AppRoute> {to}>
                    <Label label={format!("{} ({})", class.name, class.starters.len())}
                        color={if active { patternfly_yew::prelude::Color::Blue } else { patternfly_yew::prelude::Color::Grey }}/>
                </Link<AppRoute>>
            </FlexItem>
        }
    });
    html! {
        <div class="pf-v6-u-p-md"><Stack gutter=true>
            <h2>{loaded.name.clone()}</h2>
            {for results.fetched_at.as_ref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| html! {
                <div>{format!("Stand: {}", date_time(t.timestamp_millis()))}</div>
            })}
            <Flex space_items={[SpaceItems::Small]}>{for chips}</Flex>
            {for selected.map(|class| table(results, class, &loaded.known))}
        </Stack></div>
    }
}

#[derive(Properties, PartialEq)]
pub struct ResultsLinkProps {
    pub id: String,
}

/// "Ergebnisse" in the album, when the album has an event at timescoring.
#[function_component]
pub fn ResultsLink(props: &ResultsLinkProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let has = use_state(|| false);
    {
        let (has, id) = (has.clone(), props.id.clone());
        use_effect_with((access.is_some(), props.id.clone()), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    if let Ok(Some(album)) = access.album_data(&id).await {
                        has.set(album.timescoring_event.is_some());
                    }
                });
            }
        });
    }
    if !*has {
        return html! {};
    }
    let to = AppRoute::Album { id: props.id.clone(), view: AlbumRoute::Results { class: None } };
    html! {<Link<AppRoute> {to}>{"Ergebnisse"}</Link<AppRoute>>}
}
