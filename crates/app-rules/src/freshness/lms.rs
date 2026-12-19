//! Which term an LMS course's keys age by.
use crate::freshness::Term;
use crate::school::lms::id_of;
use crate::workspace::dates::japan_today;
use chrono::{DateTime, Utc};
use serde_json::Value;

/// An enrolled LMS course as stored, for planning its keys.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredLmsCourse {
    pub id: u64,
    pub title: String,
    /// Academic year from the shortname.
    pub year: Option<i32>,
    /// The quarter the course starts in.
    pub quarter: Option<u8>,
    /// Terms (`2026-3Q`) whose timetable grid lists the course.
    pub shown_in: Vec<String>,
}

pub fn stored_course(course: &Value) -> Option<StoredLmsCourse> {
    let title = ["ja", "en"]
        .iter()
        .find_map(|lang| {
            course
                .pointer(&format!("/title/{lang}"))
                .and_then(Value::as_str)
        })
        .or_else(|| course.get("shortname").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    Some(StoredLmsCourse {
        id: id_of(course.get("lmsId"))?,
        title,
        year: course
            .get("year")
            .and_then(Value::as_i64)
            .map(|year| year as i32),
        quarter: course
            .pointer("/quarters/0")
            .and_then(Value::as_str)
            .and_then(|quarter| quarter.strip_suffix('Q'))
            .and_then(|quarter| quarter.parse().ok()),
        shown_in: course
            .get("timetables")
            .and_then(Value::as_object)
            .map(|terms| {
                terms
                    .iter()
                    .filter(|(_, meetings)| meetings.is_array())
                    .map(|(term, _)| term.clone())
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// The LMS quarter now, as `(academic year, quarter)`, by the month in
/// Japan.
pub fn current_lms_term(now: DateTime<Utc>) -> (i32, u8) {
    let term = crate::workspace::dates::Term::by_month(japan_today(now));
    (term.year, term.quarter)
}

/// The term a course's keys age by. A course the current grid lists, or
/// one starting in the current quarter, is current; one of an earlier
/// academic year is frozen; anything else (an earlier or later quarter, an
/// unknown year) is past.
pub fn lms_course_term(course: &StoredLmsCourse, current: (i32, u8)) -> Term {
    let label = format!("{}-{}Q", current.0, current.1);
    if course.shown_in.contains(&label) {
        return Term::Current;
    }
    match course.year {
        Some(year) if year < current.0 => Term::Frozen,
        Some(year) if year == current.0 && course.quarter == Some(current.1) => Term::Current,
        _ => Term::Past,
    }
}

#[cfg(test)]
#[path = "../tests/freshness__lms.rs"]
mod tests;
