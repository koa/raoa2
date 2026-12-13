//! Tag changes that are collected locally and sent with "Speichern" (like in the classic client).

use crate::data::storage::{AlbumEntry, PendingKeyword};
use std::collections::HashMap;

/// The entries as they will look after the pending changes were saved. Entries without a change are copied as they
/// are.
pub fn apply(entries: &[AlbumEntry], pending: &HashMap<String, PendingKeyword>) -> Vec<AlbumEntry> {
    if pending.is_empty() {
        return entries.to_vec();
    }
    let mut by_entry: HashMap<&str, Vec<&PendingKeyword>> = HashMap::new();
    for change in pending.values() {
        by_entry.entry(change.entry_id.as_str()).or_default().push(change);
    }
    entries
        .iter()
        .map(|entry| {
            let Some(changes) = by_entry.get(&*entry.entry_id) else {
                return entry.clone();
            };
            let mut keywords: Vec<Box<str>> = entry.keywords.to_vec();
            for change in changes {
                let present = keywords.iter().position(|k| **k == *change.keyword);
                match (change.add, present) {
                    (true, None) => keywords.push(change.keyword.as_str().into()),
                    (false, Some(index)) => {
                        keywords.remove(index);
                    }
                    _ => {}
                }
            }
            AlbumEntry {
                keywords: keywords.into_boxed_slice(),
                ..entry.clone()
            }
        })
        .collect()
}

/// What has to be stored and deleted when a tag is added to or removed from entries. The opposite of a waiting change
/// cancels it.
pub fn change(
    existing: &HashMap<String, PendingKeyword>,
    album_id: &str,
    entry_ids: &[String],
    keyword: &str,
    add: bool,
) -> (Vec<PendingKeyword>, Vec<String>) {
    let mut store = Vec::new();
    let mut delete = Vec::new();
    for entry_id in entry_ids {
        let key = PendingKeyword::key_of(album_id, entry_id, keyword);
        match existing.get(&key) {
            Some(waiting) if waiting.add != add => delete.push(key),
            Some(_) => {}
            None => store.push(PendingKeyword::new(album_id, entry_id, keyword, add)),
        }
    }
    (store, delete)
}

#[cfg(test)]
mod test {
    use super::*;

    fn entry(id: &str, keywords: &[&str]) -> AlbumEntry {
        AlbumEntry {
            album_id: "a".into(),
            entry_id: id.into(),
            name: id.into(),
            target_width: 3,
            target_height: 2,
            created: None,
            keywords: keywords.iter().map(|k| (*k).into()).collect(),
            camera_model: None,
            exposure_time: None,
            f_number: None,
            focal_length_35: None,
            iso_speed_ratings: None,
            content_type: None,
        }
    }
    fn map(list: Vec<PendingKeyword>) -> HashMap<String, PendingKeyword> {
        list.into_iter().map(|p| (p.key.clone(), p)).collect()
    }
    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn pending_changes_show_in_the_entries() {
        let entries = vec![entry("1", &["Pferd"]), entry("2", &[]), entry("3", &["Start"])];
        let pending = map(vec![
            PendingKeyword::new("a", "1", "Pferd", false),
            PendingKeyword::new("a", "2", "Sieger", true),
        ]);
        let result = apply(&entries, &pending);
        assert!(result[0].keywords.is_empty());
        assert_eq!(&*result[1].keywords[0], "Sieger");
        assert_eq!(result[2], entries[2]);
    }
    #[test]
    fn a_tag_that_is_there_is_not_added_twice() {
        let entries = vec![entry("1", &["Pferd"])];
        let pending = map(vec![PendingKeyword::new("a", "1", "Pferd", true)]);
        assert_eq!(apply(&entries, &pending)[0].keywords.len(), 1);
    }
    #[test]
    fn the_opposite_cancels_a_waiting_change() {
        let (store, delete) = change(&HashMap::new(), "a", &ids(&["1", "2"]), "Pferd", true);
        assert_eq!((store.len(), delete.len()), (2, 0));
        let existing = map(store);
        let (store, delete) = change(&existing, "a", &ids(&["1", "3"]), "Pferd", false);
        // entry 1: the add is taken back; entry 3: a new remove
        assert_eq!(delete, vec![PendingKeyword::key_of("a", "1", "Pferd")]);
        assert_eq!(store, vec![PendingKeyword::new("a", "3", "Pferd", false)]);
        // the same again changes nothing
        let (store, delete) = change(&existing, "a", &ids(&["1"]), "Pferd", true);
        assert!(store.is_empty() && delete.is_empty());
    }
}
