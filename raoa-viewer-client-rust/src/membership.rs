//! Time ranges of the membership of a user in a group, to the day.
//!
//! The server stores instants `[from, until)`. The page shows days: `from` is the first day, `until` the last day
//! (inclusive), a missing bound is open. A day starts at midnight of the local time of the browser, so "until the
//! 15th" is sent as the start of the 16th.

use chrono::{DateTime, Days, Local, NaiveDate, TimeZone, Utc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Period {
    /// first day of the membership
    pub from: Option<NaiveDate>,
    /// last day of the membership
    pub until: Option<NaiveDate>,
}

impl Period {
    pub const UNLIMITED: Period = Period { from: None, until: None };

    fn first(&self) -> NaiveDate {
        self.from.unwrap_or(NaiveDate::MIN)
    }
    fn last(&self) -> NaiveDate {
        self.until.unwrap_or(NaiveDate::MAX)
    }
    /// An end before the start is no range.
    pub fn is_valid(&self) -> bool {
        self.first() <= self.last()
    }
    pub fn is_unlimited(&self) -> bool {
        self.from.is_none() && self.until.is_none()
    }
    /// The range as the instants of the server.
    pub fn to_instants(&self) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
        (
            self.from.and_then(start_of_day),
            self.until.and_then(|d| d.checked_add_days(Days::new(1))).and_then(start_of_day),
        )
    }
    pub fn from_instants(from: Option<DateTime<Utc>>, until: Option<DateTime<Utc>>) -> Period {
        Period {
            from: from.map(|t| t.with_timezone(&Local).date_naive()),
            // the end is exclusive: the last day is the one before it
            until: until.and_then(|t| t.with_timezone(&Local).date_naive().checked_sub_days(Days::new(1))),
        }
    }
}

fn start_of_day(day: NaiveDate) -> Option<DateTime<Utc>> {
    let midnight = day.and_hms_opt(0, 0, 0)?;
    // a day without midnight (change of the time) starts at the next valid time
    Local
        .from_local_datetime(&midnight)
        .earliest()
        .or_else(|| Local.from_local_datetime(&(midnight + chrono::Duration::hours(1))).earliest())
        .map(|t| t.with_timezone(&Utc))
}

/// Sorted by start; ranges that overlap or follow each other directly become one. Invalid ranges are dropped.
pub fn normalize(periods: &[Period]) -> Vec<Period> {
    let mut sorted: Vec<Period> = periods.iter().copied().filter(Period::is_valid).collect();
    sorted.sort_by_key(|p| p.first());
    let mut result: Vec<Period> = Vec::new();
    for period in sorted {
        match result.last_mut() {
            Some(last)
                if last.until.is_none()
                    || period.first() <= last.last().checked_add_days(Days::new(1)).unwrap_or(NaiveDate::MAX) =>
            {
                if last.until.is_some() && (period.until.is_none() || period.last() > last.last()) {
                    last.until = period.until;
                }
            }
            _ => result.push(period),
        }
    }
    result
}

/// Two ranges that share a day, to warn before they are merged.
pub fn overlap(periods: &[Period]) -> bool {
    let mut valid: Vec<Period> = periods.iter().copied().filter(Period::is_valid).collect();
    valid.sort_by_key(|p| p.first());
    valid.windows(2).any(|pair| pair[1].first() <= pair[0].last())
}

pub fn describe(period: &Period) -> String {
    let format = |d: NaiveDate| d.format("%d.%m.%Y").to_string();
    match (period.from, period.until) {
        (None, None) => "unbegrenzt".into(),
        (Some(from), None) => format!("ab {}", format(from)),
        (None, Some(until)) => format!("bis {}", format(until)),
        (Some(from), Some(until)) => format!("{} bis {}", format(from), format(until)),
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn day(d: u32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(2026, 3, d)
    }
    fn period(from: u32, until: u32) -> Period {
        Period { from: day(from), until: day(until) }
    }

    #[test]
    fn the_last_day_is_included() {
        let (from, until) = period(1, 15).to_instants();
        let (from, until) = (from.unwrap(), until.unwrap());
        assert_eq!(
            Period::from_instants(Some(from), Some(until)),
            period(1, 15)
        );
        // the range ends at the start of the 16th, local time
        assert_eq!(until.with_timezone(&Local).date_naive(), day(16).unwrap());
    }
    #[test]
    fn open_bounds_stay_open() {
        assert_eq!(Period::UNLIMITED.to_instants(), (None, None));
        assert_eq!(Period::from_instants(None, None), Period::UNLIMITED);
        let (from, until) = Period { from: day(4), until: None }.to_instants();
        assert!(from.is_some() && until.is_none());
    }
    #[test]
    fn overlapping_and_touching_ranges_merge() {
        assert_eq!(normalize(&[period(10, 12), period(1, 5), period(5, 8)]), vec![period(1, 8), period(10, 12)]);
        assert_eq!(normalize(&[period(1, 5), period(6, 8)]), vec![period(1, 8)]);
        assert_eq!(normalize(&[period(1, 20), period(5, 8)]), vec![period(1, 20)]);
    }
    #[test]
    fn an_open_end_swallows_the_rest() {
        assert_eq!(
            normalize(&[Period { from: day(3), until: None }, period(5, 8), period(10, 12)]),
            vec![Period { from: day(3), until: None }]
        );
        assert_eq!(
            normalize(&[period(1, 4), Period { from: day(3), until: None }]),
            vec![Period { from: day(1), until: None }]
        );
    }
    #[test]
    fn invalid_ranges_are_dropped() {
        assert_eq!(normalize(&[period(9, 3), period(1, 2)]), vec![period(1, 2)]);
        assert!(!period(9, 3).is_valid());
    }
    #[test]
    fn overlap_needs_a_shared_day() {
        assert!(overlap(&[period(1, 5), period(5, 8)]));
        assert!(!overlap(&[period(1, 5), period(6, 8)]));
        assert!(!overlap(&[]));
    }
    #[test]
    fn description_in_german() {
        assert_eq!(describe(&Period::UNLIMITED), "unbegrenzt");
        assert_eq!(describe(&period(1, 15)), "01.03.2026 bis 15.03.2026");
        assert_eq!(describe(&Period { from: day(1), until: None }), "ab 01.03.2026");
    }
}
