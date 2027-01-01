//! What the forms of the person's own records save. A field Core does not
//! know is ignored, as an older editor may still send one; the entries made
//! from the list of operations refuse it (`super::given`).
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// A weekly personal event.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(
    feature = "operations",
    derive(schemars::JsonSchema),
    schemars(deny_unknown_fields)
)]
#[serde(rename_all = "camelCase")]
pub struct EventFields {
    pub title: String,
    /// Weekdays, 1 = Monday … 7 = Sunday; at least one.
    pub days: Vec<u8>,
    /// HH:MM, Japan time.
    pub start_time: String,
    /// HH:MM, Japan time.
    pub end_time: String,
    #[cfg_attr(feature = "ts", ts(optional))]
    pub room: Option<String>,
    /// #rrggbb.
    #[cfg_attr(feature = "ts", ts(optional))]
    pub color: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum ExceptionKind {
    /// No classes that day.
    NoClass,
    Holiday,
    Break,
    /// Another weekday's classes: `replacementDay` names it.
    Replacement,
}

/// A date the person set apart from the school's calendar.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(
    feature = "operations",
    derive(schemars::JsonSchema),
    schemars(deny_unknown_fields)
)]
#[serde(rename_all = "camelCase")]
pub struct CalendarExceptionDraft {
    /// YYYY-MM-DD.
    pub date: String,
    #[serde(rename = "type")]
    pub kind: ExceptionKind,
    /// The weekday whose classes meet, 1 = Monday … 7 = Sunday; required
    /// for a replacement.
    #[cfg_attr(feature = "ts", ts(optional))]
    pub replacement_day: Option<u8>,
    /// What the calendar calls the day; not empty.
    pub label: String,
}

/// The dates an intensive course (集中講義) meets on.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(
    feature = "operations",
    derive(schemars::JsonSchema),
    schemars(deny_unknown_fields)
)]
#[serde(rename_all = "camelCase")]
pub struct IntensiveDraft {
    /// The first date, YYYY-MM-DD.
    pub from: String,
    /// The last date, YYYY-MM-DD.
    pub to: String,
    /// The first and last teaching period of an ordinary day.
    pub periods: [u8; 2],
    /// Every day it meets, each from `from` to `to`; no other day has a class.
    pub days: Vec<IntensiveDayDraft>,
    #[cfg_attr(feature = "ts", ts(optional))]
    pub room: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(
    feature = "operations",
    derive(schemars::JsonSchema),
    schemars(deny_unknown_fields)
)]
#[serde(rename_all = "camelCase")]
pub struct IntensiveDayDraft {
    /// YYYY-MM-DD.
    pub date: String,
    /// This day's first and last teaching period.
    // A stored day may have none (`contracts::IntensiveDay`) and comes back
    // as it is when the form saves another one.
    #[cfg_attr(feature = "operations", schemars(required))]
    pub periods: Option<[u8; 2]>,
}
