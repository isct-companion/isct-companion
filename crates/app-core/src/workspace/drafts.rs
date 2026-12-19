//! What a `draft` holds, for the entries made from the list of operations.
//! The app's own forms send a row as they hold it, with any field a newer
//! version stored on it; a caller who only has the schema is told of a field
//! that is misspelt or does not exist.
use super::WorkspaceIntent;
use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::Value;

/// A course of the person's own. Fields left out keep their value, or start
/// empty on a new course. A course from the school takes only `title`,
/// `instructor` and `color`, all three replaced together (one left out
/// follows the school again), and `onTimetable`.
#[allow(dead_code, reason = "read through its schema and its refusals")]
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct CourseDraft {
    title: Option<String>,
    code: Option<String>,
    instructor: Option<String>,
    credits: Option<f64>,
    instruction_language: Option<Language>,
    /// #rrggbb.
    color: Option<String>,
    meetings: Option<Vec<MeetingDraft>>,
    url: Option<String>,
    /// Shown on the timetable; a new course is unless this is false.
    on_timetable: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum Language {
    Ja,
    En,
    JaEn,
    Other,
}

/// One weekly class time of a course.
#[allow(dead_code, reason = "read through its schema and its refusals")]
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct MeetingDraft {
    /// Weekdays, 1 = Monday … 7 = Sunday.
    days: Vec<u8>,
    /// The teaching periods, such as [1, 2]; empty for times outside them.
    periods: Vec<u8>,
    /// HH:MM, Japan time: when the first period starts, or the class's own.
    start_time: String,
    /// HH:MM, Japan time.
    end_time: String,
    room: String,
    /// YYYY-nQ, when it does not meet in every quarter of the course.
    term_ids: Option<Vec<String>>,
    /// The first date it meets, YYYY-MM-DD.
    valid_from: Option<String>,
    /// The last date it meets, YYYY-MM-DD.
    valid_to: Option<String>,
}

/// A weekly personal event.
#[allow(dead_code, reason = "read through its schema and its refusals")]
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct EventFields {
    title: String,
    /// Weekdays, 1 = Monday … 7 = Sunday; at least one.
    days: Vec<u8>,
    /// HH:MM, Japan time.
    start_time: String,
    /// HH:MM, Japan time.
    end_time: String,
    room: Option<String>,
    /// #rrggbb.
    color: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum ExceptionKind {
    /// No classes that day.
    NoClass,
    Holiday,
    Break,
    /// Another weekday's classes: `replacementDay` names it.
    Replacement,
}

/// A date the person set apart from the school's calendar.
#[allow(dead_code, reason = "read through its schema and its refusals")]
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct CalendarExceptionDraft {
    /// YYYY-MM-DD.
    date: String,
    #[serde(rename = "type")]
    kind: ExceptionKind,
    /// The weekday whose classes meet, 1 = Monday … 7 = Sunday; required
    /// for a replacement.
    replacement_day: Option<u8>,
    /// What the calendar calls the day; not empty.
    label: String,
}

/// The dates an intensive course (集中講義) meets on.
#[allow(dead_code, reason = "read through its schema and its refusals")]
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct IntensiveDraft {
    /// The first date, YYYY-MM-DD.
    from: String,
    /// The last date, YYYY-MM-DD.
    to: String,
    /// The first and last teaching period of an ordinary day.
    periods: [u8; 2],
    /// Every day it meets, each from `from` to `to`; no other day has a class.
    days: Vec<IntensiveDayDraft>,
    room: Option<String>,
}

#[allow(dead_code, reason = "read through its schema and its refusals")]
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct IntensiveDayDraft {
    /// YYYY-MM-DD.
    date: String,
    /// This day's first and last teaching period.
    periods: [u8; 2],
}

impl WorkspaceIntent {
    /// Why the intent's draft is not of the shape its schema gives.
    pub(crate) fn check_draft(&self) -> Result<(), serde_json::Error> {
        match self {
            Self::SaveCourse { draft, .. } => fits::<CourseDraft>(draft),
            Self::SaveEvent { draft, .. } => fits::<EventFields>(draft),
            Self::SaveCalendarException { draft, .. } => fits::<CalendarExceptionDraft>(draft),
            Self::SaveIntensiveSchedule { draft, .. } => fits::<IntensiveDraft>(draft),
            _ => Ok(()),
        }
    }
}

fn fits<T: DeserializeOwned>(draft: &Value) -> Result<(), serde_json::Error> {
    T::deserialize(draft).map(|_| ())
}
