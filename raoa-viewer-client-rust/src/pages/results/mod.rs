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
    utils::locale::{date_time, day_time, time},
};
use model::{known_names, normalize, parse, Class, Results, Score, Starter};
use crate::pages::app::params::FilterParams;
use patternfly_yew::prelude::{Alert, AlertType, Flex, FlexItem, Label, Spinner, SpaceItems, Stack};
use std::rc::Rc;
use yew::{
    function_component, html, html_nested, platform::spawn_local, use_context, use_effect_with, use_state, Callback, Html,
    MouseEvent, Properties,
};
use tokio_stream::StreamExt;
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

/// Why the results cannot be shown. The text is made when it is shown.
#[derive(Debug, thiserror::Error)]
enum LoadError {
    #[error("{0}")]
    Data(#[from] crate::data::DataAccessError),
    #[error("Album nicht gefunden")]
    AlbumNotFound,
    #[error("{0}")]
    Parse(#[from] model::ParseError),
}

async fn load(access: &DataAccess, id: &str) -> Result<Loaded, LoadError> {
    let album = access
        .graphql::<Timescoring>(timescoring::Variables { album_id: id.to_string() })
        .await?
        .album_by_id
        .ok_or(LoadError::AlbumNotFound)?;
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

/// The photos of the album as (time in milliseconds, entry id), oldest first.
type Photos = Rc<Vec<(i64, String)>>;

/// The first photo shortly before `t` (half a minute): the grid opens there and the run follows on the next rows.
/// `None` when there is no photo within 20 minutes after it (the photographer was elsewhere): a link to a photo of
/// another hour would only mislead.
fn photo_at(photos: &[(i64, String)], t: i64) -> Option<&str> {
    let i = photos.partition_point(|p| p.0 < t - 30_000);
    photos.get(i).filter(|p| p.0 <= t + 20 * 60_000).map(|p| p.1.as_str())
}

fn photo_link(album: &str, photos: &[(i64, String)], t: i64, text: String) -> Html {
    match photo_at(photos, t) {
        Some(entry) => {
            let to = AppRoute::Album {
                id: album.to_string(),
                view: AlbumRoute::Grid { filter: FilterParams::default(), select: None, focus: Some(entry.to_string()) },
            };
            html! {<Link<AppRoute> {to}>{text}</Link<AppRoute>>}
        }
        None => html! {<span>{text}</span>},
    }
}

/// The times of a driver: start of the dressage test, the obstacles of the marathon and the start in the cones, each
/// with a link to the photos.
fn times(starter: &Starter, album: &str, photos: &[(i64, String)]) -> Html {
    let dressage = starter.dressage_start.map(|start| {
        html! {<div>{"Dressur, Start: "}{photo_link(album, photos, start, day_time(start))}</div>}
    });
    let cones = starter.cones_start.map(|start| {
        let text = day_time(start.at);
        html! {<div>
            {"Hindernisfahren, Start: "}{if start.estimated { "ca. " } else { "" }}{photo_link(album, photos, start.at, text)}
            {if start.estimated { html! {<span class="result-hint">{" (aus der Startreihenfolge berechnet)"}</span>} } else { html! {} }}
        </div>}
    });
    let obstacles = (!starter.obstacles.is_empty()).then(|| {
        html! {
            <div>
                {"Marathon, Hindernisse (Zeit der Erfassung, etwa Ende der Durchfahrt): "}
                {for starter.obstacles.iter().map(|o| {
                    // the run began as long before the entry as it took
                    let begin = o.at - (o.seconds.unwrap_or(0.0) * 1000.0) as i64;
                    html! {<span class="result-time">{format!("H{} ", o.number)}{photo_link(album, photos, begin, time(o.at))}</span>}
                })}
            </div>
        }
    });
    if dressage.is_none() && obstacles.is_none() && cones.is_none() {
        return html! {<div>{"Keine Zeiten bekannt."}</div>};
    }
    html! {<>{for dressage}{for obstacles}{for cones}</>}
}

#[derive(Properties, PartialEq)]
struct ClassTableProps {
    album: String,
    class: Class,
    show: (bool, bool, bool),
    known: Vec<Vec<String>>,
    photos: Photos,
}

#[function_component]
fn ClassTable(props: &ClassTableProps) -> Html {
    let open = use_state(|| None::<String>);
    let (show, known) = (props.show, &props.known);
    let columns = 6 + [show.0, show.1, show.2].iter().filter(|s| **s).count();
    let row = |starter: &Starter| {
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
        let has_times = starter.dressage_start.is_some() || !starter.obstacles.is_empty() || starter.cones_start.is_some();
        let is_open = open.as_deref() == Some(starter.number.as_str());
        let toggle = {
            let (open, number) = (open.clone(), starter.number.clone());
            Callback::from(move |_: MouseEvent| open.set(if open.as_deref() == Some(number.as_str()) { None } else { Some(number.clone()) }))
        };
        let name = starter.name.trim_start_matches('*').to_string();
        // the name opens the times of the driver (the table scrolls sideways on a phone: no extra column)
        let name_cell = if has_times {
            html! {<button type="button" class="name-toggle" aria-expanded={is_open.to_string()} title="Zeiten anzeigen" onclick={toggle}>{name}{if is_open { " ▴" } else { " ▾" }}</button>}
        } else {
            html! {{name}}
        };
        html! {<>
            <tr class={if is_known { "fnch-known" } else { "" }} key={starter.number.clone()}>
                <td class="number">{place}</td>
                <td class="number hide-small">{starter.number.clone()}</td>
                <td>{name_cell}</td>
                <td class="number"><strong>{starter.total.as_ref().map(|t| t.points.clone()).unwrap_or_default()}</strong></td>
                <td class="hide-small">{starter.country.clone()}</td>
                <td class="hide-small">{starter.horses.clone()}</td>
                {if show.0 { html! {<td class="number">{cell(&starter.dressage)}</td>} } else { html! {} }}
                {if show.1 { html! {<td class="number">{cell(&starter.marathon)}</td>} } else { html! {} }}
                {if show.2 { html! {<td class="number">{cell(&starter.cones)}</td>} } else { html! {} }}
            </tr>
            {if is_open { html! {
                <tr class="result-times"><td colspan={columns.to_string()}><div class="result-box">{times(starter, &props.album, &props.photos)}</div></td></tr>
            } } else { html! {} }}
        </>}
    };
    html! {
        <div class="fnch-scroll"><table class="fnch-table">
            <thead><tr>
                <th>{"Rang"}</th><th class="hide-small">{"Nr."}</th><th>{"Name"}</th><th>{"Gesamt"}</th><th class="hide-small">{"Land"}</th><th class="hide-small">{"Pferde"}</th>
                {if show.0 { html! {<th>{"Dressur"}</th>} } else { html! {} }}
                {if show.1 { html! {<th>{"Marathon"}</th>} } else { html! {} }}
                {if show.2 { html! {<th>{"Hindernisse"}</th>} } else { html! {} }}
            </tr></thead>
            <tbody>{for props.class.starters.iter().map(row)}</tbody>
        </table></div>
    }
}

/// The photos of the album with their time: the stored entries, or, when the album was never opened here, the first
/// answer of the server.
async fn load_photos(access: Rc<DataAccess>, id: &str) -> Vec<(i64, String)> {
    let mut entries = access.storage().await.list_album_entries(id).await.map(|e| e.to_vec()).unwrap_or_default();
    if entries.is_empty() {
        let mut stream = access.clone().fetch_album_content_interactive(id);
        while let Some(message) = stream.next().await {
            if let crate::data::DataFetchMessage::Data(data) = message {
                entries = data.to_vec();
                break;
            }
        }
    }
    let mut photos: Vec<(i64, String)> = entries
        .iter()
        .filter_map(|e| Some((e.created.as_ref()?.as_ref().timestamp_millis(), e.entry_id.to_string())))
        .collect();
    photos.sort();
    photos
}

/// The results of the album, one class at a time (`?class=` in the address).
#[function_component]
pub fn AlbumResults(props: &ResultsProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| None::<Result<Rc<Loaded>, LoadError>>);
    let photos = use_state(|| Photos::default());
    {
        let (access, photos, id) = (access.clone(), photos.clone(), props.id.clone());
        use_effect_with((access.is_some(), props.id.clone()), move |_| {
            if let Some(access) = access {
                spawn_local(async move { photos.set(Rc::new(load_photos(access, &id).await)) });
            }
        });
    }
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
            return html! {<div class="pf-v6-u-p-md"><Alert r#type={AlertType::Danger} title={e.to_string()}/></div>}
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
            {for selected.map(|class| html! {
                <ClassTable album={props.id.clone()} class={class.clone()}
                    show={(results.has_dressage(), results.has_marathon(), results.has_cones())}
                    known={loaded.known.clone()} photos={(*photos).clone()}/>
            })}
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

#[cfg(test)]
mod tests {
    use super::photo_at;

    #[test]
    fn finds_the_first_photo_at_the_time_but_not_a_far_one() {
        let min = 60_000;
        let photos: Vec<(i64, String)> =
            vec![(10 * min, "a".into()), (11 * min, "b".into()), (12 * min, "c".into()), (500 * min, "z".into())];
        // shortly before the first photo of the run: half a minute of room
        assert_eq!(photo_at(&photos, 11 * min + 20_000), Some("b"));
        assert_eq!(photo_at(&photos, 11 * min + 40_000), Some("c"));
        // earlier than all photos, but within 20 minutes: the first one
        assert_eq!(photo_at(&photos, 5 * min), Some("a"));
        // the next photo is hours away: no link
        assert_eq!(photo_at(&photos, 100 * min), None);
        // after the last photo
        assert_eq!(photo_at(&photos, 600 * min), None);
        assert_eq!(photo_at(&[], 5), None);
    }
}
