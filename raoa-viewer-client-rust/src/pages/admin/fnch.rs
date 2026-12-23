//! "Gruppen von Swiss Equestrian aktualisieren": the riders of each competition (the album label
//! `fnch-competition-id`) are put into their group (the group label `fnch-competitor-id`) and the group gets access to
//! the album.

use crate::data::{
    server_api::graphql::model::{
        admin_update_credentials, fnch_data, fnch_riders, AdminUpdateCredentials, FnchData, FnchRiders,
    },
    DataAccess, DataAccessError,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use thiserror::Error;

const COMPETITION_ID: &str = "fnch-competition-id";
const COMPETITOR_ID: &str = "fnch-competitor-id";

/// The riders as the viewer keeps them in the album (`.fnch.json`).
#[derive(Deserialize)]
struct Riders {
    riders: Vec<i64>,
}

/// Why the data of an event could not be read. The text is made when it is shown.
#[derive(Debug, Error)]
pub enum FetchError {
    #[error("{0}")]
    Data(#[from] DataAccessError),
    #[error("noch keine Teilnehmer gespeichert (der Koordinator holt sie täglich; in den Albumeinstellungen lässt sich das Album sofort abrufen)")]
    Missing,
    #[error("{0}")]
    Parse(#[from] serde_json::Error),
}

/// Why the groups could not be updated.
#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("{0}")]
    Data(#[from] DataAccessError),
}

/// The outcome of the update: how many participations were found, and the events that could not be read.
#[derive(Debug)]
pub struct GroupUpdate {
    count: usize,
    events: usize,
    /// the names of the albums of an event and why it was not readable
    failed: Box<[(Box<str>, FetchError)]>,
}

impl std::fmt::Display for GroupUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} Teilnahmen gefunden in {} Veranstaltungen",
            self.count, self.events
        )?;
        if !self.failed.is_empty() {
            f.write_str(". Nicht lesbar: ")?;
            for (index, (albums, error)) in self.failed.iter().enumerate() {
                if index > 0 {
                    f.write_str("; ")?;
                }
                write!(f, "{albums}: {error}")?;
            }
        }
        Ok(())
    }
}

/// The ids of the riders of an event: the viewer reads them from the source once and keeps them in the album.
async fn competitors(access: &DataAccess, album_id: &str) -> std::result::Result<HashSet<i64>, FetchError> {
    let album = access
        .graphql::<FnchRiders>(fnch_riders::Variables {
            album_id: album_id.to_string(),
        })
        .await?
        .album_by_id
        .and_then(|a| a.fnch)
        .ok_or(FetchError::Missing)?;
    let riders: Riders = serde_json::from_str(&album)?;
    Ok(riders.riders.into_iter().collect())
}

/// The riders of the first album of an event that has them.
async fn first_riders(
    access: &DataAccess,
    albums: &[(String, String)],
) -> std::result::Result<HashSet<i64>, FetchError> {
    let mut last = FetchError::Missing;
    for (album_id, _) in albums {
        match competitors(access, album_id).await {
            Ok(riders) => return Ok(riders),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Puts the riders into their groups.
pub async fn update_groups(access: &DataAccess) -> std::result::Result<GroupUpdate, UpdateError> {
    let data = access.graphql::<FnchData>(fnch_data::Variables {}).await?;
    // albums per event: several albums (days, classes) may belong to the same competition
    let mut events: HashMap<i64, Vec<(String, String)>> = HashMap::new();
    for album in data.list_albums {
        if let Some(id) = album
            .labels
            .iter()
            .find(|l| l.label_name == COMPETITION_ID)
            .and_then(|l| l.label_value.trim().parse().ok())
        {
            events
                .entry(id)
                .or_default()
                .push((album.id, album.name.unwrap_or_default()));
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
    // the viewer keeps the riders in each album: albums of the same event are read once (the first one that answers)
    for albums in events.values() {
        match first_riders(access, albums).await {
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
            Err(e) => failed.push((
                albums
                    .iter()
                    .map(|a| a.1.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into(),
                e,
            )),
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
            .await?;
    }
    Ok(GroupUpdate {
        count,
        events: events.len(),
        failed: failed.into(),
    })
}
