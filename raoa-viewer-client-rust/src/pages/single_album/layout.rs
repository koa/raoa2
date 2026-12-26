//! Layout of an album: day headers and justified rows of images, calculated once per list of entries.
//!
//! All heights are known without touching the DOM: a row is as high as `1 / (sum of the aspect ratios)` of the
//! width, a header has a fixed height. So the page only has to render the rows near the viewport and fills the rest
//! with spacers of the exact height. That keeps an album with tens of thousands of photos fast.

use crate::data::storage::AlbumEntry;
use chrono::{DateTime, Datelike, Local, NaiveDate};
use std::ops::Range;

/// Height of a day header in pixels (see `li.day-header` in local.scss).
pub const HEADER_PX: f64 = 40.0;
/// A row is filled up to this sum of aspect ratios, i.e. it is about `width / row_ratio` high: the smaller, the bigger
/// the photos. The user chooses one of `ZOOM_RATIOS`.
pub const ZOOM_RATIOS: [f64; 7] = [3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 13.0];
/// The index in `ZOOM_RATIOS` that is used until the user zooms.
pub const DEFAULT_ZOOM: usize = 3;
#[cfg(test)]
const ROW_RATIO: f64 = ZOOM_RATIOS[DEFAULT_ZOOM];
/// Sizes of photos taken with the same camera differ by a pixel or two (1.4981 or 1.5019 instead of 1.5): a row may
/// exceed `ROW_RATIO` by this factor, otherwise four photos of 3:2 land exactly on the limit and the row holds
/// three or four of them by chance.
const ROW_TOLERANCE: f64 = 1.04;
/// The last row of a day is not stretched to the full width if it is filled less than this (it keeps the height of a
/// full row and ends early, like the last line of a paragraph).
const SHORT_ROW: f64 = 0.85;
/// Row heights are rounded to this resolution (units per width). The same rounded value is used for the style of the
/// row and for the spacers, otherwise the spacers drift away from the real rows.
pub const HEIGHT_SCALE: f64 = 100_000.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Header(NaiveDate, usize),
    /// The entries `start..end`; `height` in `1 / HEIGHT_SCALE` of the width.
    Row {
        start: usize,
        end: usize,
        height: u32,
    },
}

impl Item {
    /// Height in units of the width.
    fn fraction(&self) -> f64 {
        match self {
            Item::Header(..) => 0.0,
            Item::Row { height, .. } => *height as f64 / HEIGHT_SCALE,
        }
    }
    fn headers(&self) -> u32 {
        matches!(self, Item::Header(..)) as u32
    }
}

#[derive(Debug)]
pub struct Layout {
    items: Vec<Item>,
    /// `fraction[i]`: summed height of the items before `i` in units of the width; one more element than items.
    fraction: Vec<f64>,
    /// `headers[i]`: number of headers before item `i`.
    headers: Vec<u32>,
}

fn aspect_ratio(entry: &AlbumEntry) -> f64 {
    entry.target_width.max(1) as f64 / entry.target_height.max(1) as f64
}

fn day(entry: &AlbumEntry) -> Option<NaiveDate> {
    entry.created.as_ref().and_then(|date| {
        let local: DateTime<Local> = (*date.as_ref()).into();
        NaiveDate::from_ymd_opt(local.year(), local.month(), local.day())
    })
}

impl Default for Layout {
    fn default() -> Self {
        Self::from_items(Vec::new())
    }
}

impl Layout {
    pub fn new(entries: &[AlbumEntry], row_ratio: f64) -> Self {
        Self::build(entries, row_ratio, true)
    }

    /// The rows without day headers, running over the days (the page of the stars: few photos from many days).
    pub fn continuous(entries: &[AlbumEntry], row_ratio: f64) -> Self {
        Self::build(entries, row_ratio, false)
    }

    fn build(entries: &[AlbumEntry], row_ratio: f64, by_day: bool) -> Self {
        let mut items = Vec::new();
        let mut group_start = 0;
        while group_start < entries.len() {
            let group_day = day(&entries[group_start]);
            let group_end = if by_day {
                entries[group_start..]
                    .iter()
                    .position(|e| day(e) != group_day)
                    .map_or(entries.len(), |p| group_start + p)
            } else {
                entries.len()
            };
            if let (true, Some(date)) = (by_day, group_day) {
                items.push(Item::Header(date, group_end - group_start));
            }
            let mut row_start = group_start;
            let mut sum = 0.0;
            for (idx, entry) in entries.iter().enumerate().take(group_end).skip(group_start) {
                let ratio = aspect_ratio(entry);
                if idx > row_start && sum + ratio > row_ratio * ROW_TOLERANCE {
                    items.push(Self::row(row_start, idx, sum, row_ratio, false));
                    row_start = idx;
                    sum = 0.0;
                }
                sum += ratio;
            }
            items.push(Self::row(row_start, group_end, sum, row_ratio, true));
            group_start = group_end;
        }
        Self::from_items(items)
    }

    fn row(start: usize, end: usize, ratio_sum: f64, row_ratio: f64, last_of_day: bool) -> Item {
        let fill = if last_of_day && ratio_sum < row_ratio * SHORT_ROW {
            row_ratio
        } else {
            ratio_sum
        };
        Item::Row {
            start,
            end,
            height: ((HEIGHT_SCALE / fill) as u32).max(1),
        }
    }

    fn from_items(items: Vec<Item>) -> Self {
        let mut fraction = Vec::with_capacity(items.len() + 1);
        let mut headers = Vec::with_capacity(items.len() + 1);
        let (mut f, mut h) = (0.0, 0);
        for item in &items {
            fraction.push(f);
            headers.push(h);
            f += item.fraction();
            h += item.headers();
        }
        fraction.push(f);
        headers.push(h);
        Self {
            items,
            fraction,
            headers,
        }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Distance of the top of item `index` from the top of the list in pixels.
    pub fn offset(&self, index: usize, width: f64) -> f64 {
        self.fraction[index] * width + self.headers[index] as f64 * HEADER_PX
    }

    /// The item that contains the position `y` (pixels from the top of the list).
    pub fn item_at(&self, y: f64, width: f64) -> usize {
        let count = self.items.len();
        if count == 0 {
            return 0;
        }
        partition_point(count, |i| self.offset(i, width) <= y)
            .saturating_sub(1)
            .min(count - 1)
    }

    /// Height of the items `range` as `(units of the width, number of headers)`, to be filled with a spacer.
    pub fn extent(&self, range: Range<usize>) -> (f64, u32) {
        (
            self.fraction[range.end] - self.fraction[range.start],
            self.headers[range.end] - self.headers[range.start],
        )
    }

    /// The items to render: those from one screen above to two screens below the visible area.
    ///
    /// `list_top` is the position of the list top relative to the viewport (negative when scrolled down).
    pub fn visible(&self, width: f64, list_top: f64, view_height: f64) -> Range<usize> {
        let from = -list_top - view_height;
        let to = -list_top + 2.0 * view_height;
        // first item that ends below `from`, first item that starts after `to`
        let first = partition_point(self.items.len(), |i| self.offset(i + 1, width) < from);
        let last = partition_point(self.items.len(), |i| self.offset(i, width) <= to);
        first..last.max(first)
    }
}

/// Number of leading indexes in `0..len` for which `pred` holds (`pred` must be monotonic).
fn partition_point(len: usize, pred: impl Fn(usize) -> bool) -> usize {
    let (mut low, mut high) = (0, len);
    while low < high {
        let mid = (low + high) / 2;
        if pred(mid) {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

#[cfg(test)]
mod test {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn entry(id: usize, width: u32, height: u32, day: Option<u32>) -> AlbumEntry {
        AlbumEntry {
            album_id: "a".into(),
            entry_id: id.to_string().into(),
            name: format!("{id}.jpg").into(),
            target_width: width,
            target_height: height,
            created: day.map(|d| Utc.with_ymd_and_hms(2024, 6, d, 12, 0, 0).unwrap().into()),
            keywords: Box::new([]),
            camera_model: None,
            exposure_time: None,
            f_number: None,
            focal_length_35: None,
            iso_speed_ratings: None,
            content_type: None,
            starred: false,
        }
    }
    #[test]
    fn rows_are_filled_up_to_the_ratio() {
        // ratio 1.5 each: four fit (6.0), the fifth starts a new row
        let entries: Vec<_> = (0..5).map(|i| entry(i, 3, 2, Some(1))).collect();
        let layout = Layout::new(&entries, ROW_RATIO);
        let rows: Vec<_> = layout
            .items()
            .iter()
            .filter_map(|i| match i {
                Item::Row { start, end, .. } => Some((*start, *end)),
                _ => None,
            })
            .collect();
        assert_eq!(rows, vec![(0, 4), (4, 5)]);
        assert!(matches!(layout.items()[0], Item::Header(..)));
    }
    #[test]
    fn continuous_rows_run_over_the_days() {
        // one photo per day: by day each stands alone, continuous they fill rows of four
        let entries: Vec<_> = (0..5).map(|i| entry(i, 3, 2, Some(i as u32 + 1))).collect();
        let rows = |layout: &Layout| -> Vec<(usize, usize)> {
            layout
                .items()
                .iter()
                .filter_map(|i| match i {
                    Item::Row { start, end, .. } => Some((*start, *end)),
                    Item::Header(..) => None,
                })
                .collect()
        };
        assert_eq!(rows(&Layout::new(&entries, ROW_RATIO)).len(), 5);
        let continuous = Layout::continuous(&entries, ROW_RATIO);
        assert_eq!(rows(&continuous), vec![(0, 4), (4, 5)]);
        assert!(continuous.items().iter().all(|i| matches!(i, Item::Row { .. })));
    }
    #[test]
    fn item_at_finds_the_row_of_a_position() {
        let entries: Vec<_> = (0..12).map(|i| entry(i, 3, 2, Some(1))).collect();
        let layout = Layout::new(&entries, ROW_RATIO);
        let width = 1000.0;
        // header, three rows
        for (item, _) in layout.items().iter().enumerate() {
            let top = layout.offset(item, width);
            assert_eq!(layout.item_at(top + 1.0, width), item);
        }
        assert_eq!(layout.item_at(-5.0, width), 0);
        assert_eq!(layout.item_at(1e9, width), layout.items().len() - 1);
    }
    #[test]
    fn photos_of_the_same_shape_give_rows_of_the_same_size() {
        // 3:2 photos with a pixel more or less: always four per row
        let sizes = [
            (1200, 800),
            (1200, 799),
            (1199, 800),
            (1201, 800),
            (1200, 800),
            (1198, 800),
        ];
        let entries: Vec<_> = (0..24)
            .map(|i| {
                let (w, h) = sizes[i % sizes.len()];
                entry(i, w, h, Some(1))
            })
            .collect();
        let rows: Vec<_> = Layout::new(&entries, ROW_RATIO)
            .items()
            .iter()
            .filter_map(|i| match i {
                Item::Row { start, end, .. } => Some(end - start),
                _ => None,
            })
            .collect();
        assert_eq!(rows, vec![4; 6]);
    }
    #[test]
    fn the_last_row_of_a_day_is_not_stretched() {
        let entries: Vec<_> = (0..6).map(|i| entry(i, 3, 2, Some(1))).collect();
        let heights: Vec<_> = Layout::new(&entries, ROW_RATIO)
            .items()
            .iter()
            .filter_map(|i| match i {
                Item::Row { height, .. } => Some(*height),
                _ => None,
            })
            .collect();
        // four photos fill a row, the two others keep the height of it
        assert_eq!(heights[0], heights[1]);
    }
    #[test]
    fn a_new_day_starts_a_new_row_with_a_header() {
        let entries = vec![
            entry(0, 3, 2, Some(1)),
            entry(1, 3, 2, Some(1)),
            entry(2, 3, 2, Some(2)),
        ];
        let layout = Layout::new(&entries, ROW_RATIO);
        assert_eq!(layout.items().len(), 4); // header, row, header, row
        assert_eq!(layout.headers[layout.items().len()], 2);
    }
    #[test]
    fn empty_layout_has_a_valid_extent() {
        let layout = Layout::default();
        assert_eq!(layout.extent(0..0), (0.0, 0));
        assert_eq!(layout.visible(1000.0, 0.0, 800.0), 0..0);
        assert_eq!(Layout::new(&[], ROW_RATIO).items().len(), 0);
    }
    #[test]
    fn entries_without_date_get_no_header() {
        let layout = Layout::new(&[entry(0, 3, 2, None), entry(1, 3, 2, None)], ROW_RATIO);
        assert_eq!(layout.items().len(), 1);
    }
    #[test]
    fn extent_and_offsets_add_up() {
        let entries: Vec<_> = (0..40).map(|i| entry(i, 3, 2, Some(1 + i as u32 / 10))).collect();
        let layout = Layout::new(&entries, ROW_RATIO);
        let n = layout.items().len();
        let (fraction, headers) = layout.extent(0..n);
        assert_eq!(headers, 4);
        let total = layout.offset(n, 1000.0);
        assert!((total - (fraction * 1000.0 + 4.0 * HEADER_PX)).abs() < 1e-6);
        // the parts of a split sum up to the whole
        let (a, ha) = layout.extent(0..7);
        let (b, hb) = layout.extent(7..n);
        assert!((a + b - fraction).abs() < 1e-9);
        assert_eq!(ha + hb, headers);
    }
    #[test]
    fn visible_range_follows_the_scroll_position() {
        let entries: Vec<_> = (0..20_000)
            .map(|i| entry(i, 3, 2, Some(1 + (i as u32 / 500) % 28)))
            .collect();
        let layout = Layout::new(&entries, ROW_RATIO);
        let n = layout.items().len();
        let (width, view) = (1200.0, 800.0);
        let top = layout.visible(width, 0.0, view);
        assert_eq!(top.start, 0);
        assert!(top.end > 3 && top.end < 60, "{top:?}");
        // far down: a window of a few dozen items only
        let middle = layout.offset(n / 2, width);
        let window = layout.visible(width, -middle, view);
        assert!(window.start > 0 && window.end < n);
        assert!(window.len() < 60, "{window:?}");
        assert!(window.contains(&(n / 2)));
        // at the end
        let end = layout.visible(width, -layout.offset(n, width), view);
        assert_eq!(end.end, n);
    }
    #[test]
    fn layout_of_20k_entries_is_fast_enough() {
        let entries: Vec<_> = (0..20_000)
            .map(|i| entry(i, 3 + (i % 3) as u32, 2, Some(1 + (i as u32 / 300) % 28)))
            .collect();
        let start = std::time::Instant::now();
        let layout = Layout::new(&entries, ROW_RATIO);
        let elapsed = start.elapsed();
        assert!(layout.items().len() > 3000);
        assert!(elapsed.as_millis() < 500, "{elapsed:?}");
    }
}
