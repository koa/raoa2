//! The filter of an album: which entries the grid and the single view show. The parameters are those of the classic
//! client (`FilterParams`) plus the own stars (`star`); they are all combined with *and*: media type, time range,
//! tags, stars. The reduction (`tr`) keeps one entry per time step of what is left.

use crate::{
    data::storage::AlbumEntry,
    pages::app::params::{Combine, FilterParams, KeywordList, MediaKind},
};
use chrono::{DateTime, Local, NaiveDate, Utc};
use std::collections::BTreeMap;

/// Steps of the reduction in milliseconds, as offered in the panel.
pub const REDUCE_STEPS: [(u32, &str); 4] = [
    (0, "Alle"),
    (1_000, "Sekunde"),
    (60_000, "Minute"),
    (600_000, "10 Minuten"),
];

fn millis(entry: &AlbumEntry) -> Option<i64> {
    entry.created.as_ref().map(|c| c.as_ref().timestamp_millis())
}

/// Start of the local day of a time stamp and of the next one, in milliseconds.
pub fn day_range(millis: i64) -> Option<(i64, i64)> {
    let local: DateTime<Local> = DateTime::<Utc>::from_timestamp_millis(millis)?.into();
    let start = start_of(local.date_naive())?;
    let next = start_of(local.date_naive().succ_opt()?)?;
    Some((start, next))
}

fn start_of(day: NaiveDate) -> Option<i64> {
    day.and_hms_opt(0, 0, 0)?
        .and_local_timezone(Local)
        .earliest()
        .map(|t| t.timestamp_millis())
}

impl FilterParams {
    pub fn is_empty(&self) -> bool {
        *self == FilterParams::default()
    }
    pub fn keyword_list(&self) -> &[Box<str>] {
        self.keywords.as_ref().map_or(&[], |k| &*k.0)
    }
    pub fn combine_or(&self) -> bool {
        self.combine == Some(Combine::Or)
    }
    pub fn only_starred(&self) -> bool {
        self.starred == Some(true)
    }
    pub fn with_only_starred(mut self, only: bool) -> Self {
        self.starred = only.then_some(true);
        self
    }
    pub fn with_media(mut self, media: Option<MediaKind>) -> Self {
        self.media = media;
        self
    }
    /// A day (its start in milliseconds) or no restriction of the time.
    pub fn with_day(mut self, day: Option<i64>) -> Self {
        match day.and_then(day_range) {
            Some((from, until)) => {
                self.from = Some(from);
                self.until = Some(until);
            }
            None => {
                self.from = None;
                self.until = None;
            }
        }
        self
    }
    /// The start of the selected day, if the time range is exactly one day.
    pub fn day(&self) -> Option<i64> {
        let (from, until) = (self.from?, self.until?);
        (day_range(from) == Some((from, until))).then_some(from)
    }
    pub fn with_reduce(mut self, step: u32) -> Self {
        self.reduce = (step > 0).then_some(step);
        self
    }
    pub fn with_combine_or(mut self, or: bool) -> Self {
        self.combine = or.then_some(Combine::Or);
        self
    }
    pub fn toggle_keyword(mut self, keyword: &str) -> Self {
        let mut list = self.keyword_list().to_vec();
        match list.iter().position(|k| &**k == keyword) {
            Some(index) => {
                list.remove(index);
            }
            None => list.push(keyword.into()),
        }
        self.keywords = (!list.is_empty()).then(|| KeywordList(list.into()));
        if self.keywords.is_none() {
            self.combine = None;
        }
        self
    }

    fn media_matches(&self, entry: &AlbumEntry) -> bool {
        match self.media {
            None => true,
            Some(MediaKind::Photo) => !entry.is_video(),
            Some(MediaKind::Video) => entry.is_video(),
        }
    }
    fn star_matches(&self, entry: &AlbumEntry) -> bool {
        !self.only_starred() || entry.starred
    }
    fn time_matches(&self, entry: &AlbumEntry) -> bool {
        match (self.from, self.until) {
            (Some(from), Some(until)) => millis(entry).is_some_and(|m| m >= from && m < until),
            _ => true,
        }
    }
    fn keywords_match(&self, entry: &AlbumEntry) -> bool {
        let wanted = self.keyword_list();
        if wanted.is_empty() {
            return true;
        }
        let has = |w: &str| entry.keywords.iter().any(|k| &**k == w);
        if self.combine_or() {
            wanted.iter().any(|w| has(w))
        } else {
            wanted.iter().all(|w| has(w))
        }
    }

    /// The entries that pass the filter, in the order they came (sorted by time). `reduce` keeps an entry only if
    /// it is more than the step after the last one that was kept.
    pub fn apply(&self, entries: &[AlbumEntry]) -> Box<[AlbumEntry]> {
        let step = self.reduce.unwrap_or(0) as i64;
        let mut last = i64::MIN;
        entries
            .iter()
            .filter(|e| self.media_matches(e) && self.time_matches(e) && self.keywords_match(e) && self.star_matches(e))
            .filter(|e| match (step > 0, millis(e)) {
                (true, Some(m)) => {
                    let keep = m.saturating_sub(last) > step;
                    if keep {
                        last = m;
                    }
                    keep
                }
                _ => true,
            })
            .cloned()
            .collect()
    }
}

/// What the album offers to filter by, with counts: every group counts the entries that pass the *other* settings.
#[derive(Debug, Default, PartialEq)]
pub struct Facets {
    pub photos: usize,
    pub videos: usize,
    /// start of the day in milliseconds, count; ascending
    pub days: Box<[(i64, usize)]>,
    /// tag, count; the tags of the whole album, even with a count of 0
    pub keywords: Box<[(Box<str>, usize)]>,
    /// starred entries that pass the other settings
    pub starred: usize,
}

pub fn facets(filter: &FilterParams, entries: &[AlbumEntry]) -> Facets {
    let mut result = Facets::default();
    let mut days = BTreeMap::new();
    let mut keywords: BTreeMap<Box<str>, usize> = BTreeMap::new();
    for entry in entries {
        let media = filter.media_matches(entry);
        let time = filter.time_matches(entry);
        let tags = filter.keywords_match(entry);
        let star = filter.star_matches(entry);
        if media && time && tags && entry.starred {
            result.starred += 1;
        }
        if !star {
            continue;
        }
        if filter.time_matches(entry) && tags {
            if entry.is_video() {
                result.videos += 1;
            } else {
                result.photos += 1;
            }
        }
        if media && tags {
            if let Some((start, _)) = millis(entry).and_then(day_range) {
                *days.entry(start).or_insert(0) += 1;
            }
        }
        for keyword in entry.keywords.iter() {
            let count = keywords.entry(keyword.clone()).or_insert(0);
            if media && time {
                *count += 1;
            }
        }
    }
    result.days = days.into_iter().collect();
    result.keywords = keywords.into_iter().collect();
    result
}

#[cfg(test)]
mod test {
    use super::*;
    use chrono::TimeZone;

    fn entry(id: u32, minute: i64, video: bool, keywords: &[&str]) -> AlbumEntry {
        let when = Utc.timestamp_millis_opt(1_700_000_000_000 + minute * 60_000).unwrap();
        AlbumEntry {
            album_id: "a".into(),
            entry_id: id.to_string().into(),
            name: format!("{id}.jpg").into(),
            target_width: 3,
            target_height: 2,
            created: Some(when.into()),
            keywords: keywords.iter().map(|k| (*k).into()).collect(),
            camera_model: None,
            exposure_time: None,
            f_number: None,
            focal_length_35: None,
            iso_speed_ratings: None,
            content_type: Some(if video { "video/mp4" } else { "image/jpeg" }.into()),
            starred: false,
        }
    }
    fn ids(entries: &[AlbumEntry]) -> Vec<String> {
        entries.iter().map(|e| e.entry_id.to_string()).collect()
    }
    fn album() -> Vec<AlbumEntry> {
        vec![
            entry(1, 0, false, &["Pferd"]),
            entry(2, 1, true, &["Pferd", "Start"]),
            entry(3, 2, false, &["Start"]),
            entry(4, 3000, false, &["Pferd"]), // two days later
        ]
    }

    #[test]
    fn no_filter_passes_everything() {
        assert_eq!(FilterParams::default().apply(&album()).len(), 4);
        assert!(FilterParams::default().is_empty());
    }
    #[test]
    fn media_type() {
        let photos = FilterParams::default()
            .with_media(Some(MediaKind::Photo))
            .apply(&album());
        assert_eq!(ids(&photos), ["1", "3", "4"]);
        let videos = FilterParams::default()
            .with_media(Some(MediaKind::Video))
            .apply(&album());
        assert_eq!(ids(&videos), ["2"]);
    }
    #[test]
    fn entries_of_older_versions_count_as_photos() {
        let mut old = entry(1, 0, false, &[]);
        old.content_type = None;
        assert!(!old.is_video());
    }
    #[test]
    fn matroska_counts_as_video() {
        let mut mkv = entry(1, 0, false, &[]);
        mkv.content_type = Some("application/x-matroska".into());
        assert!(mkv.is_video());
    }
    #[test]
    fn keywords_and_or() {
        let both = FilterParams::default().toggle_keyword("Pferd").toggle_keyword("Start");
        assert_eq!(ids(&both.apply(&album())), ["2"]);
        let either = both.clone().with_combine_or(true);
        assert_eq!(ids(&either.apply(&album())), ["1", "2", "3", "4"]);
        // removing the last tag also removes the combination
        let none = both.toggle_keyword("Pferd").toggle_keyword("Start");
        assert!(none.is_empty());
    }
    #[test]
    fn one_day() {
        let first = millis(&album()[0]).unwrap();
        let day = FilterParams::default().with_day(Some(first));
        assert_eq!(day.day(), day_range(first).map(|r| r.0));
        // three entries within minutes; the fourth is days later
        assert_eq!(ids(&day.apply(&album())), ["1", "2", "3"]);
        assert_eq!(day.with_day(None), FilterParams::default());
    }
    #[test]
    fn reduce_keeps_one_per_step() {
        let entries: Vec<_> = (0..10).map(|i| entry(i, 0, false, &[])).collect();
        // all within one millisecond range => same time: the first stays
        let mut shots = entries.clone();
        for (i, e) in shots.iter_mut().enumerate() {
            e.created = Some(
                Utc.timestamp_millis_opt(1_700_000_000_000 + i as i64 * 400)
                    .unwrap()
                    .into(),
            );
        }
        let reduced = FilterParams::default().with_reduce(1_000).apply(&shots);
        // 0, 400, 800, 1200, 1600, ... keeps 0, 1200 (> 1000 after 0), 2400 (index 6)...
        assert_eq!(ids(&reduced), ["0", "3", "6", "9"]);
        assert_eq!(FilterParams::default().with_reduce(0).reduce, None);
    }
    #[test]
    fn only_starred_entries() {
        let mut entries = album();
        entries[1].starred = true;
        entries[3].starred = true;
        let only = FilterParams::default().with_only_starred(true);
        assert_eq!(ids(&only.apply(&entries)), ["2", "4"]);
        // combined with the other settings
        assert_eq!(
            ids(&only.clone().with_media(Some(MediaKind::Photo)).apply(&entries)),
            ["4"]
        );
        assert_eq!(facets(&FilterParams::default(), &entries).starred, 2);
        // the count of the stars follows the other settings, the other counts follow the star filter
        assert_eq!(
            facets(&FilterParams::default().with_media(Some(MediaKind::Video)), &entries).starred,
            1
        );
        let counts = facets(&only, &entries);
        assert_eq!((counts.photos, counts.videos, counts.starred), (1, 1, 2));
        assert!(only.with_only_starred(false).is_empty());
    }
    #[test]
    fn facets_count_with_the_other_settings() {
        let all = facets(&FilterParams::default(), &album());
        assert_eq!((all.photos, all.videos), (3, 1));
        assert_eq!(all.days.len(), 2);
        assert_eq!(all.days.iter().map(|d| d.1).sum::<usize>(), 4);
        assert_eq!(*all.keywords, [("Pferd".into(), 3), ("Start".into(), 2)]);
        // with only videos the tags count only videos, but stay in the list
        let videos = facets(&FilterParams::default().with_media(Some(MediaKind::Video)), &album());
        assert_eq!(*videos.keywords, [("Pferd".into(), 1), ("Start".into(), 1)]);
        // a tag filter changes the counts of the days, not the counts of the tags
        let tagged = facets(&FilterParams::default().toggle_keyword("Start"), &album());
        assert_eq!(tagged.days.iter().map(|d| d.1).sum::<usize>(), 2);
        assert_eq!(tagged.keywords[0].1, 3);
    }
}
