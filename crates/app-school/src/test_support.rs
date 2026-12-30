//! What the tests of the crates above take of the readers, which the crate
//! keeps to itself: pages and answers saved from the school, read as a read
//! reads them.

use crate::{
    moodle::{self, MoodleFunction},
    pages::{
        kyomu::{extract_page, parse_payload, Menu},
        lms::{Slot, TimetableGrid},
    },
};
use app_rules::school::{
    kyomu::{KyomuPayload, STUDENT_TOP},
    lms::{LmsCourseContent, LmsDeadlines, LmsEnrolment},
};
use serde::Deserialize;
use serde_json::Value;
use std::error::Error;

/// An enrolment as the tests write it: the LMS's course records and the grids
/// that place them.
#[derive(Deserialize)]
struct Enrolment {
    language: String,
    courses: Vec<Value>,
    #[serde(default)]
    timetables: Vec<Grid>,
}

#[derive(Deserialize)]
struct Grid {
    year: u32,
    quarter: String,
    slots: Vec<GridSlot>,
    unscheduled: Vec<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GridSlot {
    course_id: u64,
    day: u8,
    period: u8,
}

impl Grid {
    fn read(self) -> Result<TimetableGrid, Box<dyn Error>> {
        let slots = self.slots.into_iter().map(|slot| Slot {
            course: slot.course_id,
            day: slot.day,
            period: slot.period,
        });
        Ok(TimetableGrid {
            year: self.year,
            quarter: self.quarter.parse()?,
            slots: slots.collect(),
            unscheduled: self.unscheduled,
        })
    }
}

pub fn validate_enrolment(raw: Value) -> Result<LmsEnrolment, Box<dyn Error>> {
    let raw: Enrolment = serde_json::from_value(raw)?;
    let grids = raw.timetables.into_iter().map(Grid::read);
    let grids = grids.collect::<Result<_, _>>()?;
    Ok(moodle::validate_enrolment(raw.language, raw.courses, grids)?)
}

/// A course's outline as the course format states it, `{section, cm}`.
pub fn validate_course(course_id: u64, state: Value) -> Result<LmsCourseContent, Box<dyn Error>> {
    let outline = moodle::CourseOutline::parse_state(&state, MoodleFunction::CourseformatState);
    let outline = outline.map_err(|error| error.to_string())?;
    Ok(moodle::validate_course(course_id, outline)?)
}

/// The deadlines among calendar events, as a read keeps them.
pub fn read_deadlines(raw: LmsDeadlines) -> LmsDeadlines {
    let kept = |events: Vec<Value>| {
        let deadlines = events.iter().filter_map(moodle::DeadlineEvent::parse);
        deadlines.map(moodle::DeadlineEvent::into_record).collect()
    };
    LmsDeadlines {
        action_events: kept(raw.action_events),
        dated_events: kept(raw.dated_events),
    }
}

/// The student page `kind` saved as `html`, at the address the menu of the
/// saved `student_top` links.
pub fn student_page(
    student_top: &str,
    kind: &str,
    html: &str,
) -> Result<KyomuPayload, Box<dyn Error>> {
    let url = Menu::read(STUDENT_TOP, student_top)?.url(kind)?;
    let read = extract_page(&url, html);
    let (_, payload) = parse_payload(&serde_json::to_string(&read)?)?;
    payload.ok_or_else(|| "no payload".into())
}
