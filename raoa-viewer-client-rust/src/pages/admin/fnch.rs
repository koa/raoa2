//! "Gruppen von Swiss Equestrian aktualisieren": the riders of each competition (the album label
//! `fnch-competition-id`) are put into their group (the group label `fnch-competitor-id`) and the group gets access to
//! the album.

use crate::data::{
    server_api::graphql::model::{
        admin_update_credentials, fnch_data, AdminUpdateCredentials, FnchData,
    },
    DataAccess,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

const COMPETITION_ID: &str = "fnch-competition-id";
const COMPETITOR_ID: &str = "fnch-competitor-id";
const EVENTS_URL: &str = "https://info.swiss-equestrian.ch/resultate/veranstaltungen";

#[derive(Deserialize)]
struct Event {
    pruefungen: Vec<Competition>,
}
#[derive(Deserialize)]
struct Competition {
    id: i64,
}
#[derive(Deserialize)]
struct Results {
    resultate: Vec<Result>,
}
#[derive(Deserialize)]
struct Result {
    reiter_id: i64,
}

async fn get<T: for<'de> Deserialize<'de>>(url: &str) -> std::result::Result<T, String> {
    let response = reqwest::get(url).await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("{} von {url}", response.status()));
    }
    response.json().await.map_err(|e| e.to_string())
}

/// The ids of the riders of an event.
async fn competitors(event_id: i64) -> std::result::Result<HashSet<i64>, String> {
    let event: Event = get(&format!("{EVENTS_URL}/{event_id}.json")).await?;
    let mut result = HashSet::new();
    for competition in event.pruefungen {
        let results: Results = get(&format!("{EVENTS_URL}/{event_id}.json?pruefung_id={}", competition.id)).await?;
        result.extend(results.resultate.into_iter().map(|r| r.reiter_id));
    }
    Ok(result)
}

/// Returns the text for the user: how many participations were found, and the events that could not be read.
pub async fn update_groups(access: &DataAccess) -> std::result::Result<String, String> {
    let data = access.graphql::<FnchData>(fnch_data::Variables {}).await.map_err(|e| e.to_string())?;
    // albums per event: several albums (days, classes) may belong to the same competition
    let mut events: HashMap<i64, Vec<(String, String)>> = HashMap::new();
    for album in data.list_albums {
        if let Some(id) = album
            .labels
            .iter()
            .find(|l| l.label_name == COMPETITION_ID)
            .and_then(|l| l.label_value.trim().parse().ok())
        {
            events.entry(id).or_default().push((album.id, album.name.unwrap_or_default()));
        }
    }
    let mut groups: HashMap<i64, String> = HashMap::new();
    for group in data.list_groups {
        if let Some(id) = group
            .labels
            .iter()
            .find(|l| l.label_name == COMPETITOR_ID)
            .and_then(|l| l.label_value.trim().parse().ok())
        {
            groups.insert(id, group.id);
        }
    }
    let mut updates = Vec::new();
    let mut failed = Vec::new();
    for (event_id, albums) in &events {
        match competitors(*event_id).await {
            Ok(riders) => {
                for rider in riders {
                    if let Some(group_id) = groups.get(&rider) {
                        for (album_id, _) in albums {
                            updates.push(admin_update_credentials::SingleGroupVisibilityUpdate {
                                group_id: group_id.clone(),
                                album_id: album_id.clone(),
                                is_member: true,
                            });
                        }
                    }
                }
            }
            Err(e) => failed.push(format!("{}: {e}", albums.iter().map(|a| a.1.as_str()).collect::<Vec<_>>().join(", "))),
        }
    }
    let count = updates.len();
    if count > 0 {
        access
            .graphql::<AdminUpdateCredentials>(admin_update_credentials::Variables {
                update: admin_update_credentials::CredentialUpgrade {
                    user_updates: Vec::new(),
                    group_updates: updates,
                    group_membership_updates: Vec::new(),
                },
            })
            .await
            .map_err(|e| e.to_string())?;
    }
    let mut text = format!("{count} Teilnahmen gefunden in {} Veranstaltungen", events.len());
    if !failed.is_empty() {
        text.push_str(&format!(". Nicht lesbar: {}", failed.join("; ")));
    }
    Ok(text)
}
