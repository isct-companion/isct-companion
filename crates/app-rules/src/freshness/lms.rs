//! Which term an LMS course's keys age by.
use crate::freshness::Term;
use crate::text::locale::Localized;
use crate::workspace::dates::japan_today;
use crate::workspace::school_records::{LmsCourseRecord, LmsGridSlot};
use chrono::{DateTime, Utc};
use std::collections::BTreeMap;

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

impl StoredLmsCourse {
    /// The course as the LMS lists it.
    pub fn new(
        id: u64,
        (title, shortname): (&Localized, &str),
        year: Option<i32>,
        quarters: &[String],
        timetables: &BTreeMap<String, Option<Vec<LmsGridSlot>>>,
    ) -> Self {
        let title = title.ja.as_deref().or(title.en.as_deref());
        let quarter = quarters.first();
        let shown_in = timetables.iter().filter(|(_, slots)| slots.is_some());
        Self {
            id,
            title: title.unwrap_or(shortname).to_owned(),
            year,
            quarter: quarter.and_then(|quarter| quarter.strip_suffix('Q')?.parse().ok()),
            shown_in: shown_in.map(|(term, _)| term.clone()).collect(),
        }
    }
}

impl From<&LmsCourseRecord> for StoredLmsCourse {
    fn from(course: &LmsCourseRecord) -> Self {
        let names = (&course.title, course.shortname.as_str());
        Self::new(course.lms_id, names, course.year, &course.quarters, &course.timetables)
    }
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
