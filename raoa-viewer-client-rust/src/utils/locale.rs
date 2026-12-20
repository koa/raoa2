//! Dates and times in the language and format of the user (the browser's language list), not a fixed one.

use chrono::{Datelike, NaiveDate};
use js_sys::{Date, Object, Reflect};
use wasm_bindgen::JsValue;

/// The preferred language of the user, for example `de-CH`.
fn locale() -> String {
    web_sys::window()
        .and_then(|window| window.navigator().language())
        .unwrap_or_else(|| "de-CH".to_string())
}

fn options(pairs: &[(&str, &str)]) -> JsValue {
    let options = Object::new();
    for (key, value) in pairs {
        let _ = Reflect::set(&options, &JsValue::from_str(key), &JsValue::from_str(value));
    }
    options.into()
}

fn format(date: &Date, options: &JsValue) -> String {
    date.to_locale_string(&locale(), options)
        .as_string()
        .unwrap_or_default()
}

fn from_millis(millis: i64) -> Date {
    Date::new(&JsValue::from_f64(millis as f64))
}

const DAY_LONG: &[(&str, &str)] = &[
    ("weekday", "long"),
    ("day", "numeric"),
    ("month", "long"),
    ("year", "numeric"),
];
const DAY_SHORT: &[(&str, &str)] = &[
    ("weekday", "short"),
    ("day", "numeric"),
    ("month", "long"),
    ("year", "numeric"),
];

/// "Montag, 1. Januar 2024": a calendar day (of the local time), as a header.
pub fn day_long(day: NaiveDate) -> String {
    let date = Date::new_with_year_month_day(day.year() as u32, day.month0() as i32, day.day() as i32);
    format(&date, &options(DAY_LONG))
}

/// "Mo., 1. Januar 2024": the day of a point in time, in a list.
pub fn day_short(millis: i64) -> String {
    format(&from_millis(millis), &options(DAY_SHORT))
}

/// "14:03:07" (or "2:03:07 PM" where that is the habit): the time of a point in time.
pub fn time(millis: i64) -> String {
    format(
        &from_millis(millis),
        &options(&[("hour", "numeric"), ("minute", "2-digit"), ("second", "2-digit")]),
    )
}

/// "Sa., 20. Sept. 2025, 10:42": day and time of a point in time in one piece, as the language of the browser writes it
/// (the sign while scrolling the grid, the times of the drivers).
pub fn day_time(millis: i64) -> String {
    format(
        &from_millis(millis),
        &options(&[
            ("weekday", "short"),
            ("day", "numeric"),
            ("month", "short"),
            ("year", "numeric"),
            ("hour", "numeric"),
            ("minute", "2-digit"),
        ]),
    )
}

/// Date and time of a point in time.
pub fn date_time(millis: i64) -> String {
    format(
        &from_millis(millis),
        &options(&[("dateStyle", "medium"), ("timeStyle", "short")]),
    )
}

/// "14. Dezember 2026": the date of a point in time, without the time.
pub fn date(millis: i64) -> String {
    format(&from_millis(millis), &options(&[("dateStyle", "long")]))
}
