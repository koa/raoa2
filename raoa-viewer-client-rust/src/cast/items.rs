//! Turns entries (album id, entry id) into what the Chromecast loads: signed links that work without a login.

use super::api::CastItem;
use crate::{
    data::{
        server_api::graphql::model::{cast_entry, CastEntry},
        DataAccess,
    },
    utils::host,
};
use futures_util::future::join_all;

/// Size of the photos and videos on the Chromecast (pixels, the server has these sizes).
const PHOTO_LENGTH: i64 = 1600;
const VIDEO_LENGTH: i64 = 1600;
/// How long the links work: the longest the server allows, so a presentation can run the whole evening.
const VALID_SECONDS: i64 = 24 * 3600;
/// Requests at the same time.
const PARALLEL: usize = 6;

pub struct Resolved {
    pub items: Vec<CastItem>,
    /// entries without a usable preview (a video that is not converted yet, a photo not processed yet)
    pub missing: usize,
}

/// The address with host and path, as the Chromecast needs it (the server may answer with another host name).
fn absolute(uri: &str) -> String {
    let relative = match url::Url::parse(uri) {
        Ok(url) => match url.query() {
            Some(query) => format!("{}?{query}", url.path()),
            None => url.path().to_string(),
        },
        Err(_) => uri.to_string(),
    };
    format!("{}{relative}", host())
}

async fn resolve_one(access: &DataAccess, album: &str, entry: &str) -> Result<Option<CastItem>, String> {
    let data = access
        .graphql::<CastEntry>(cast_entry::Variables {
            album_id: album.to_string(),
            entry_id: entry.to_string(),
            photo_length: PHOTO_LENGTH,
            video_length: VIDEO_LENGTH,
            valid_for_seconds: VALID_SECONDS,
        })
        .await
        .map_err(|e| e.to_string())?;
    let Some(found) = data.album_by_id.and_then(|a| a.album_entry) else {
        return Ok(None);
    };
    let video = found.content_type.as_deref().is_some_and(|t| t.starts_with("video/"));
    let (uri, content_type) = if video {
        (found.video_stream_uri, "video/mp4")
    } else {
        (found.signed_thumbnail_uri, "image/jpeg")
    };
    Ok(uri.map(|uri| CastItem {
        url: absolute(&uri),
        content_type: content_type.to_string(),
        album: album.to_string(),
        entry: entry.to_string(),
        name: found.name.unwrap_or_else(|| entry.to_string()),
        video,
    }))
}

/// The signed links of the entries, in the order of the entries.
pub async fn resolve(access: &DataAccess, entries: &[(String, String)]) -> Result<Resolved, String> {
    let mut items = Vec::new();
    let mut missing = 0;
    for chunk in entries.chunks(PARALLEL) {
        let results = join_all(chunk.iter().map(|(album, entry)| resolve_one(access, album, entry))).await;
        for result in results {
            match result? {
                Some(item) => items.push(item),
                None => missing += 1,
            }
        }
    }
    Ok(Resolved { items, missing })
}
