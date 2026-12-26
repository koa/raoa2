use std::rc::Rc;

use crate::data::server_api::graphql::model::DateTime;
use log::info;
use ordered_float::OrderedFloat;
use rexie::{Index, KeyRange, ObjectStore, Rexie, TransactionMode};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use wasm_bindgen::JsValue;

const INDEX_DB_NAME: &str = "photos";
const ALBUM_LIST: &str = "albums";
const ALBUM_ENTRIES: &str = "album_entries";
const ALBUM_ENTRIES_IDX_ALBUM: &str = "album";
const PENDING_KEYWORDS: &str = "pending_keywords";
const PENDING_KEYWORDS_IDX_ALBUM: &str = "album";
const PENDING_STARS: &str = "pending_stars";
const PENDING_STARS_IDX_ALBUM: &str = "album";
const UPLOADED_FILES: &str = "uploaded_files";
const DIASHOW: &str = "diashow";
const OFFLINE: &str = "offline";

#[derive(Debug)]
pub struct StorageAccess {
    db: Rexie,
}

#[derive(Debug, Error, Clone)]
pub enum StorageError {
    #[error("Error from index db: {}", describe(.0.as_ref()))]
    IndexDb(Rc<rexie::Error>),
    #[error("Error serializing to JSValue: {0}")]
    SerdeWasmBindgen(Rc<serde_wasm_bindgen::Error>),
}

/// The message of an error with the causes behind it: `rexie::Error` alone only says "idb error", the reason (for
/// example a blocked or refused database) is in the error below it.
fn describe(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(inner) = cause {
        text.push_str(": ");
        text.push_str(&inner.to_string());
        cause = inner.source();
    }
    text
}

impl From<serde_wasm_bindgen::Error> for StorageError {
    fn from(value: serde_wasm_bindgen::Error) -> Self {
        StorageError::SerdeWasmBindgen(Rc::new(value))
    }
}
impl From<rexie::Error> for StorageError {
    fn from(value: rexie::Error) -> Self {
        StorageError::IndexDb(Rc::new(value))
    }
}

impl StorageAccess {
    pub async fn new() -> Result<StorageAccess, StorageError> {
        let db = Rexie::builder(INDEX_DB_NAME)
            .version(6)
            .add_object_store(ObjectStore::new(ALBUM_LIST).key_path("id"))
            .add_object_store(
                ObjectStore::new(ALBUM_ENTRIES)
                    .key_path("entry_id")
                    .add_index(Index::new(ALBUM_ENTRIES_IDX_ALBUM, "album_id")),
            )
            .add_object_store(
                ObjectStore::new(PENDING_KEYWORDS)
                    .key_path("key")
                    .add_index(Index::new(PENDING_KEYWORDS_IDX_ALBUM, "album_id")),
            )
            .add_object_store(
                ObjectStore::new(PENDING_STARS)
                    .key_path("key")
                    .add_index(Index::new(PENDING_STARS_IDX_ALBUM, "album_id")),
            )
            .add_object_store(ObjectStore::new(UPLOADED_FILES).key_path("file_id"))
            .add_object_store(ObjectStore::new(DIASHOW).key_path("key"))
            .add_object_store(ObjectStore::new(OFFLINE).key_path("album_id"))
            .build()
            .await?;
        Ok(StorageAccess { db })
    }
    /// Forgets the albums and their entries that were loaded (they are fetched again when needed). Waiting tag
    /// changes, the uploads of the import and the presentation stay.
    pub async fn clear_cached_albums(&self) -> Result<(), StorageError> {
        let tx = self
            .db
            .transaction(&[ALBUM_LIST, ALBUM_ENTRIES, OFFLINE], TransactionMode::ReadWrite)?;
        tx.store(ALBUM_LIST)?.clear().await?;
        tx.store(ALBUM_ENTRIES)?.clear().await?;
        // the pictures are gone with the cache, so no album is "offline" any more
        tx.store(OFFLINE)?.clear().await?;
        Ok(())
    }
    /// The albums that the user keeps for offline use.
    pub async fn list_offline(&self) -> Result<Box<[Box<str>]>, StorageError> {
        let tx = self.db.transaction(&[OFFLINE], TransactionMode::ReadOnly)?;
        let values = tx.store(OFFLINE)?.get_all(None, None).await?;
        Ok(values
            .iter()
            .filter_map(|v| {
                js_sys::Reflect::get(v, &JsValue::from_str("album_id"))
                    .ok()?
                    .as_string()
                    .map(Box::from)
            })
            .collect())
    }
    pub async fn set_offline(&self, album_id: &str, offline: bool) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[OFFLINE], TransactionMode::ReadWrite)?;
        let store = tx.store(OFFLINE)?;
        if offline {
            let object = js_sys::Object::new();
            let _ = js_sys::Reflect::set(&object, &JsValue::from_str("album_id"), &JsValue::from_str(album_id));
            store.put(&object.into(), None).await?;
        } else {
            store.delete(JsValue::from_str(album_id)).await?;
        }
        Ok(())
    }
    /// The photos of the presentation, as `(album id, entry id)`.
    pub async fn list_diashow(&self) -> Result<Box<[EntryKey]>, StorageError> {
        let tx = self.db.transaction(&[DIASHOW], TransactionMode::ReadOnly)?;
        let values = tx.store(DIASHOW)?.get_all(None, None).await?;
        Ok(values.iter().filter_map(diashow_from_js).collect())
    }
    pub async fn add_diashow(&self, entries: &[EntryKey]) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[DIASHOW], TransactionMode::ReadWrite)?;
        let store = tx.store(DIASHOW)?;
        for (album, entry) in entries {
            store.put(&diashow_to_js(album, entry), None).await?;
        }
        Ok(())
    }
    pub async fn remove_diashow(&self, entries: &[EntryKey]) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[DIASHOW], TransactionMode::ReadWrite)?;
        let store = tx.store(DIASHOW)?;
        for (album, entry) in entries {
            store.delete(JsValue::from_str(&diashow_key(album, entry))).await?;
        }
        Ok(())
    }
    /// All files that were uploaded for an import and are not yet deleted from their source directory.
    pub async fn list_uploaded_files(&self) -> Result<Vec<UploadedFile>, StorageError> {
        let tx = self.db.transaction(&[UPLOADED_FILES], TransactionMode::ReadOnly)?;
        let values = tx.store(UPLOADED_FILES)?.get_all(None, None).await?;
        Ok(values.iter().filter_map(UploadedFile::from_js).collect())
    }
    pub async fn store_uploaded_files(&self, files: &[UploadedFile]) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[UPLOADED_FILES], TransactionMode::ReadWrite)?;
        let store = tx.store(UPLOADED_FILES)?;
        for file in files {
            store.put(&file.to_js(), None).await?;
        }
        Ok(())
    }
    pub async fn remove_uploaded_files(&self, ids: &[Box<str>]) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[UPLOADED_FILES], TransactionMode::ReadWrite)?;
        let store = tx.store(UPLOADED_FILES)?;
        for id in ids {
            store.delete(JsValue::from_str(id)).await?;
        }
        Ok(())
    }
    pub async fn remove_all_uploaded_files(&self) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[UPLOADED_FILES], TransactionMode::ReadWrite)?;
        tx.store(UPLOADED_FILES)?.clear().await?;
        Ok(())
    }
    pub async fn list_albums(&self) -> Result<Box<[AlbumDetails]>, StorageError> {
        let tx = self.db.transaction(&[ALBUM_LIST], TransactionMode::ReadOnly)?;
        let album_list_index = tx.store(ALBUM_LIST)?;
        let albums = album_list_index
            .get_all(None, None)
            .await?
            .into_iter()
            .map(serde_wasm_bindgen::from_value::<AlbumDetails>)
            .collect::<Result<_, _>>()?;
        Ok(albums)
    }
    pub async fn store_album(&self, data: AlbumDetails) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[ALBUM_LIST], TransactionMode::ReadWrite)?;
        let store = tx.store(ALBUM_LIST)?;
        let v = serde_wasm_bindgen::to_value(&data)?;
        store.put(&v, None).await?;
        Ok(())
    }
    pub async fn remove_album(&self, id: &str) -> Result<(), StorageError> {
        let tx = self
            .db
            .transaction(&[ALBUM_LIST, ALBUM_ENTRIES], TransactionMode::ReadWrite)?;
        let entries_store = tx.store(ALBUM_ENTRIES)?;
        let key_value = JsValue::from_str(id);
        let key = KeyRange::only(&key_value).map_err(rexie::Error::IdbError)?;
        let mut offset = 0;
        loop {
            let entries = entries_store
                .index(ALBUM_ENTRIES_IDX_ALBUM)?
                .scan(Some(key.clone()), Some(1000), Some(offset), None)
                .await?;
            if entries.is_empty() {
                break;
            }
            info!("Remove {} entries", { entries.len() });
            offset += entries.len() as u32;
            for (key, _) in entries {
                entries_store.delete(key).await?;
            }
        }
        let store = tx.store(ALBUM_LIST)?;
        store.delete(key_value).await?;

        Ok(())
    }

    pub async fn get_album_by_id(&self, id: &str) -> Result<Option<AlbumDetails>, StorageError> {
        let tx = self.db.transaction(&[ALBUM_LIST], TransactionMode::ReadWrite)?;
        let store = tx.store(ALBUM_LIST)?;

        let entry_value = store.get(JsValue::from_str(id)).await?;
        if let Some(entry_value) = entry_value {
            if entry_value.is_object() {
                Ok(Some(serde_wasm_bindgen::from_value(entry_value)?))
            } else {
                Ok(None)
            }
        } else {
            Ok(None)
        }
    }
    pub async fn get_album_entry(&self, entry_id: &str) -> Result<Option<AlbumEntry>, StorageError> {
        let tx = self.db.transaction(&[ALBUM_ENTRIES], TransactionMode::ReadWrite)?;
        let store = tx.store(ALBUM_ENTRIES)?;
        let entry_value = store.get(JsValue::from_str(entry_id)).await?;
        if let Some(entry_value) = entry_value {
            if entry_value.is_object() {
                Ok(Some(serde_wasm_bindgen::from_value(entry_value)?))
            } else {
                Ok(None)
            }
        } else {
            Ok(None)
        }
    }
    pub async fn list_album_entries(&self, album_id: &str) -> Result<Box<[AlbumEntry]>, StorageError> {
        let tx = self.db.transaction(&[ALBUM_ENTRIES], TransactionMode::ReadOnly)?;
        let store = tx.store(ALBUM_ENTRIES)?;
        let index = store.index(ALBUM_ENTRIES_IDX_ALBUM)?;
        let key_value = JsValue::from_str(album_id);
        let range = KeyRange::only(&key_value).map_err(rexie::Error::IdbError)?;
        let key = Some(range);

        let total_amount = index.count(key.clone()).await?;
        let mut ret = Vec::with_capacity(total_amount as usize);
        for entry in index.get_all(key, None).await? {
            ret.push(serde_wasm_bindgen::from_value(entry)?);
        }
        Ok(ret.into_boxed_slice())
    }
    /// The tag changes of an album that are not sent to the server yet.
    pub async fn list_pending_keywords(&self, album_id: &str) -> Result<Box<[PendingKeyword]>, StorageError> {
        let tx = self.db.transaction(&[PENDING_KEYWORDS], TransactionMode::ReadOnly)?;
        let index = tx.store(PENDING_KEYWORDS)?.index(PENDING_KEYWORDS_IDX_ALBUM)?;
        let key_value = JsValue::from_str(album_id);
        let range = KeyRange::only(&key_value).map_err(rexie::Error::IdbError)?;
        index
            .get_all(Some(range), None)
            .await?
            .into_iter()
            .map(|v| serde_wasm_bindgen::from_value(v).map_err(StorageError::from))
            .collect()
    }
    pub async fn store_pending_keywords(
        &self,
        changes: impl IntoIterator<Item = PendingKeyword>,
    ) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[PENDING_KEYWORDS], TransactionMode::ReadWrite)?;
        let store = tx.store(PENDING_KEYWORDS)?;
        for change in changes {
            store.put(&serde_wasm_bindgen::to_value(&change)?, None).await?;
        }
        Ok(())
    }
    pub async fn delete_pending_keywords(&self, keys: impl IntoIterator<Item = Box<str>>) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[PENDING_KEYWORDS], TransactionMode::ReadWrite)?;
        let store = tx.store(PENDING_KEYWORDS)?;
        for key in keys {
            store.delete(JsValue::from_str(&key)).await?;
        }
        Ok(())
    }
    /// The stars that are not on the server yet: of one album, or of all albums.
    pub async fn list_pending_stars(&self, album_id: Option<&str>) -> Result<Box<[PendingStar]>, StorageError> {
        let tx = self.db.transaction(&[PENDING_STARS], TransactionMode::ReadOnly)?;
        let store = tx.store(PENDING_STARS)?;
        let values = match album_id {
            Some(album_id) => {
                let key_value = JsValue::from_str(album_id);
                let range = KeyRange::only(&key_value).map_err(rexie::Error::IdbError)?;
                store.index(PENDING_STARS_IDX_ALBUM)?.get_all(Some(range), None).await?
            }
            None => store.get_all(None, None).await?,
        };
        values
            .into_iter()
            .map(|v| serde_wasm_bindgen::from_value(v).map_err(StorageError::from))
            .collect()
    }
    /// Stores the wishes and sets the star of the stored entries at once (the grid and the offline copy show it).
    pub async fn store_pending_stars(&self, changes: &[PendingStar]) -> Result<(), StorageError> {
        let tx = self
            .db
            .transaction(&[PENDING_STARS, ALBUM_ENTRIES], TransactionMode::ReadWrite)?;
        let pending = tx.store(PENDING_STARS)?;
        let entries = tx.store(ALBUM_ENTRIES)?;
        for change in changes {
            pending.put(&serde_wasm_bindgen::to_value(change)?, None).await?;
            if let Some(value) = entries.get(JsValue::from_str(&change.entry_id)).await? {
                if value.is_object() {
                    let mut entry: AlbumEntry = serde_wasm_bindgen::from_value(value)?;
                    entry.starred = change.starred;
                    entries.put(&serde_wasm_bindgen::to_value(&entry)?, None).await?;
                }
            }
        }
        Ok(())
    }
    /// Marks stored entries as starred (the answer of the stars page: stars set on another device are then known to the
    /// single view before the grid read the album again).
    pub async fn mark_starred(&self, entry_ids: impl IntoIterator<Item = &str>) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[ALBUM_ENTRIES], TransactionMode::ReadWrite)?;
        let entries = tx.store(ALBUM_ENTRIES)?;
        for entry_id in entry_ids {
            if let Some(value) = entries.get(JsValue::from_str(entry_id)).await? {
                if value.is_object() {
                    let mut entry: AlbumEntry = serde_wasm_bindgen::from_value(value)?;
                    if !entry.starred {
                        entry.starred = true;
                        entries.put(&serde_wasm_bindgen::to_value(&entry)?, None).await?;
                    }
                }
            }
        }
        Ok(())
    }
    /// Drops the wishes that the server took, but only those that did not change since they were sent.
    pub async fn delete_pending_stars(&self, sent: &[PendingStar]) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[PENDING_STARS], TransactionMode::ReadWrite)?;
        let store = tx.store(PENDING_STARS)?;
        for change in sent {
            let key = JsValue::from_str(&change.key);
            if let Some(value) = store.get(key.clone()).await? {
                if value.is_object() {
                    let stored: PendingStar = serde_wasm_bindgen::from_value(value)?;
                    if stored.seq == change.seq {
                        store.delete(key).await?;
                    }
                }
            }
        }
        Ok(())
    }
    pub async fn store_album_entries(&self, entries: impl IntoIterator<Item = AlbumEntry>) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[ALBUM_ENTRIES], TransactionMode::ReadWrite)?;
        let store = tx.store(ALBUM_ENTRIES)?;
        for entry in entries {
            let value = serde_wasm_bindgen::to_value(&entry)?;
            store.put(&value, None).await?;
        }
        Ok(())
    }
    pub async fn remove_album_entries(
        &self,
        entries: impl IntoIterator<Item = &AlbumEntry>,
    ) -> Result<(), StorageError> {
        let tx = self.db.transaction(&[ALBUM_ENTRIES], TransactionMode::ReadWrite)?;
        let store = tx.store(ALBUM_ENTRIES)?;
        for entry in entries {
            store.delete(JsValue::from_str(&entry.entry_id)).await?;
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Eq, PartialEq)]
pub struct AlbumDetails {
    pub id: Box<str>,
    pub name: Box<str>,
    pub version: Box<str>,
    pub timestamp: Option<DateTime>,
    pub title_image: Option<AlbumEntry>,
    pub entry_count: u32,
    pub fnch_album_id: Option<Box<str>>,
    /// the event at timescoring (label `timescoring-event`); records of older versions have none
    #[serde(default)]
    pub timescoring_event: Option<Box<str>>,
}

impl AlbumDetails {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn timestamp(&self) -> Option<&DateTime> {
        self.timestamp.as_ref()
    }

    pub fn entry_count(&self) -> u32 {
        self.entry_count
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: Box<str>,
        name: Box<str>,
        version: Box<str>,
        timestamp: Option<DateTime>,
        entry_count: u32,
        fnch_album_id: Option<Box<str>>,
        timescoring_event: Option<Box<str>>,
        title_image: Option<AlbumEntry>,
    ) -> Self {
        Self {
            id,
            name,
            version,
            timestamp,
            title_image,
            entry_count,
            fnch_album_id,
            timescoring_event,
        }
    }
}

/// A tag change that waits for "Speichern". One record per entry and tag, the last wish wins.
#[derive(Serialize, Deserialize, Debug, Clone, Eq, PartialEq)]
pub struct PendingKeyword {
    pub key: Box<str>,
    pub album_id: Box<str>,
    pub entry_id: Box<str>,
    pub keyword: Box<str>,
    /// `true`: add the tag, `false`: remove it
    pub add: bool,
}

impl PendingKeyword {
    pub fn new(album_id: &str, entry_id: &str, keyword: &str, add: bool) -> Self {
        Self {
            key: Self::key_of(album_id, entry_id, keyword),
            album_id: album_id.into(),
            entry_id: entry_id.into(),
            keyword: keyword.into(),
            add,
        }
    }
    pub fn key_of(album_id: &str, entry_id: &str, keyword: &str) -> Box<str> {
        format!("{album_id}\u{1f}{entry_id}\u{1f}{keyword}").into()
    }
}

/// A star that is set or taken away on this device and not on the server yet. One record per entry, the last wish
/// wins; `seq` tells a newer wish from the one that was sent (it must not be dropped when the answer arrives).
#[derive(Serialize, Deserialize, Debug, Clone, Eq, PartialEq)]
pub struct PendingStar {
    pub key: Box<str>,
    pub album_id: Box<str>,
    pub entry_id: Box<str>,
    pub starred: bool,
    pub seq: u64,
}

impl PendingStar {
    pub fn new(album_id: &str, entry_id: &str, starred: bool, seq: u64) -> Self {
        Self {
            key: Self::key_of(album_id, entry_id),
            album_id: album_id.into(),
            entry_id: entry_id.into(),
            starred,
            seq,
        }
    }
    pub fn key_of(album_id: &str, entry_id: &str) -> Box<str> {
        format!("{album_id}\u{1f}{entry_id}").into()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Eq, PartialEq)]
pub struct AlbumEntry {
    pub album_id: Box<str>,
    pub entry_id: Box<str>,
    pub name: Box<str>,
    pub target_width: u32,
    pub target_height: u32,
    pub created: Option<DateTime>,
    pub keywords: Box<[Box<str>]>,
    pub camera_model: Option<Box<str>>,
    pub exposure_time: Option<u64>,
    pub f_number: Option<OrderedFloat<f32>>,
    pub focal_length_35: Option<OrderedFloat<f32>>,
    pub iso_speed_ratings: Option<OrderedFloat<f32>>,
    /// MIME type (`image/jpeg`, `video/mp4`); entries stored by older versions have none and count as photos.
    #[serde(default)]
    pub content_type: Option<Box<str>>,
    /// The signed-in person starred the entry (entries stored by older versions have no field: no star).
    #[serde(default)]
    pub starred: bool,
}

/// Whether a MIME type of the server is a video. Matroska is not `video/…` for the server (Tika says
/// `application/x-matroska`), but plays as a video.
pub fn is_video_type(content_type: &str) -> bool {
    content_type.starts_with("video/") || content_type == "application/x-matroska"
}

impl AlbumEntry {
    pub fn is_video(&self) -> bool {
        self.content_type.as_deref().is_some_and(is_video_type)
    }
    pub fn album_id(&self) -> &str {
        &self.album_id
    }
    pub fn entry_id(&self) -> &str {
        &self.entry_id
    }
}
#[cfg(test)]
mod test {
    use std::time::Duration;

    use crate::data::storage::AlbumEntry;

    #[test]
    fn test_serialize_duration() {
        let original_duration = Some(Duration::from_nanos(625000));
        let duration_as_string = serde_json::to_string(&original_duration).unwrap();
        //println!("Duration: {duration_as_string}");
        let copied_duration: Option<Duration> = serde_json::from_str(&duration_as_string).unwrap();
        assert_eq!(original_duration, copied_duration);
        //println!("Restored: {copied_duration:?}");
    }
    #[test]
    fn test_serialize_album_entry() {
        let original_entry = [AlbumEntry {
            album_id: "aid".to_string().into_boxed_str(),
            entry_id: "eid".to_string().into_boxed_str(),
            name: "my big picture".to_string().into_boxed_str(),
            target_width: 0,
            target_height: 0,
            created: None,
            keywords: Box::new([]),
            camera_model: None,
            exposure_time: Some(Duration::from_nanos(625000).as_nanos() as u64),
            f_number: None,
            focal_length_35: None,
            iso_speed_ratings: None,
            content_type: None,
            starred: true,
        }];
        let entry_as_string = serde_json::to_string(&original_entry).unwrap();
        //println!("Duration: {entry_as_string}");
        let copied_entry: [AlbumEntry; 1] = serde_json::from_str(&entry_as_string).unwrap();
        //println!("Restored: {copied_entry:?}");
        assert_eq!(original_entry, copied_entry);
    }
}

/// A file of an import that is on the server: where it came from on this device and how far its commit is.
/// The handles of the file system access api are stored as they are (structured clone), so this is not serde.
#[derive(Debug, Clone)]
pub struct UploadedFile {
    pub file_id: Box<str>,
    pub filename: Box<str>,
    pub size: f64,
    pub committed: bool,
    /// the id of the commit job on the server, as long as it runs
    pub commit_enqueued: Option<Box<str>>,
    /// the album the file goes to; none while no autoadd time lies before its time of recording (the file waits on
    /// the server, a corrected autoadd places it)
    pub suggested_album: Option<Box<str>>,
    /// the time of recording (milliseconds) by which the album is chosen; none for uploads of older versions, which
    /// keep the album the server chose
    pub capture_time: Option<f64>,
    /// when the upload ended (milliseconds); the server deletes an upload after 24 hours (none: older versions)
    pub uploaded_at: Option<f64>,
    pub source_file: JsValue,
    pub source_directory: JsValue,
    /// git id of the file in its album, read back and checked by the server after the commit; deleting the file
    /// on the device needs it to be the id of the file there (none: committed by an older version, not checked)
    pub object_id: Option<Box<str>>,
}

impl UploadedFile {
    fn to_js(&self) -> JsValue {
        let object = js_sys::Object::new();
        let set = |key: &str, value: JsValue| {
            let _ = js_sys::Reflect::set(&object, &JsValue::from_str(key), &value);
        };
        set("file_id", JsValue::from_str(&self.file_id));
        set("filename", JsValue::from_str(&self.filename));
        set("size", JsValue::from_f64(self.size));
        set("committed", JsValue::from_bool(self.committed));
        set(
            "commit_enqueued",
            self.commit_enqueued
                .as_deref()
                .map(JsValue::from_str)
                .unwrap_or(JsValue::NULL),
        );
        set(
            "suggested_album",
            self.suggested_album
                .as_deref()
                .map(JsValue::from_str)
                .unwrap_or(JsValue::NULL),
        );
        set(
            "uploaded_at",
            self.uploaded_at.map(JsValue::from_f64).unwrap_or(JsValue::NULL),
        );
        set(
            "capture_time",
            self.capture_time.map(JsValue::from_f64).unwrap_or(JsValue::NULL),
        );
        set("source_file", self.source_file.clone());
        set("source_directory", self.source_directory.clone());
        set(
            "object_id",
            self.object_id
                .as_deref()
                .map(JsValue::from_str)
                .unwrap_or(JsValue::NULL),
        );
        object.into()
    }

    fn from_js(value: &JsValue) -> Option<Self> {
        let get = |key: &str| js_sys::Reflect::get(value, &JsValue::from_str(key)).ok();
        Some(UploadedFile {
            file_id: get("file_id")?.as_string()?.into(),
            filename: get("filename")?.as_string()?.into(),
            size: get("size")?.as_f64()?,
            committed: get("committed")?.as_bool().unwrap_or(false),
            commit_enqueued: get("commit_enqueued").and_then(|v| v.as_string()).map(Box::from),
            suggested_album: get("suggested_album").and_then(|v| v.as_string()).map(Box::from),
            capture_time: get("capture_time").and_then(|v| v.as_f64()),
            uploaded_at: get("uploaded_at").and_then(|v| v.as_f64()),
            source_file: get("source_file")?,
            source_directory: get("source_directory")?,
            object_id: get("object_id").and_then(|v| v.as_string()).map(Box::from),
        })
    }
}

/// An entry of an album: album id and entry id.
pub type EntryKey = (Box<str>, Box<str>);

fn diashow_key(album: &str, entry: &str) -> Box<str> {
    format!("{album}/{entry}").into()
}
fn diashow_to_js(album: &str, entry: &str) -> JsValue {
    let object = js_sys::Object::new();
    for (name, value) in [
        ("key", &*diashow_key(album, entry)),
        ("album_id", album),
        ("entry_id", entry),
    ] {
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str(name), &JsValue::from_str(value));
    }
    object.into()
}
fn diashow_from_js(value: &JsValue) -> Option<EntryKey> {
    let get = |name: &str| {
        js_sys::Reflect::get(value, &JsValue::from_str(name))
            .ok()?
            .as_string()
            .map(Box::from)
    };
    Some((get("album_id")?, get("entry_id")?))
}
