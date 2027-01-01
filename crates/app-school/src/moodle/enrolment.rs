//! `lms.enrolment`: the enrolled courses and the timetable grids that place
//! them.
use super::fields::{flag, id, text};
use crate::pages::{
    lms::{Slot, TimetableGrid},
    SchoolParseError,
};
use app_rules::school::lms::{
    decode_entities, lms_url, LmsCourse, LmsEnrolment, LmsTimetable, LMS_WWWROOT,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const MAX_COURSES: usize = 500;
const MAX_GRIDS: usize = 80;
const MAX_SLOTS: usize = 500;
const MAX_UNSCHEDULED: usize = 200;

/// The academic year in the `[2026]` suffix of a listed course's shortname.
pub(super) fn course_year(course: &Value) -> Option<i32> {
    let shortname = text(course, "shortname")?.trim_end();
    let inner = shortname.strip_suffix(']')?;
    let open = inner.rfind('[')?;
    let year = &inner[open + 1..];
    (year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit()))
        .then(|| year.parse().ok())
        .flatten()
}

/// The trust boundary of `lms.enrolment`. The course list is the inventory
/// courses are marked missing against, so one invalid course or unreadable
/// grid rejects the whole key rather than dropping a course.
pub(crate) fn validate_enrolment(
    language: String,
    listed: Vec<Value>,
    grids: Vec<TimetableGrid>,
) -> Result<LmsEnrolment, SchoolParseError> {
    if listed.len() > MAX_COURSES || grids.len() > MAX_GRIDS {
        return Err("LMS enrolment exceeds a collection limit".into());
    }

    let mut ids = HashSet::new();
    let mut courses = Vec::with_capacity(listed.len());
    for value in listed {
        let course = parse_course(&value).ok_or("LMS enrolment lists a course without an id")?;
        if ids.insert(course.id) {
            courses.push(course);
        }
    }
    let mut timetables = Vec::with_capacity(grids.len());
    for grid in grids {
        timetables.push(place_courses(grid, &ids).ok_or("LMS timetable grid is unreadable")?);
    }

    Ok(LmsEnrolment { language, courses, timetables })
}

/// Only a record without an id is no course: one odd name or link must not
/// keep the whole course list from ever committing.
fn parse_course(record: &Value) -> Option<LmsCourse> {
    let course_id = id(record, "id").filter(|id| *id != 0)?;
    let named = |key| text(record, key).unwrap_or_default();
    let shortname = named("shortname");
    let fullname = Some(named("fullname")).filter(|name| !name.trim().is_empty());
    let fullname = decode_entities(fullname.unwrap_or(shortname));
    let viewurl = Some(named("viewurl")).filter(|url| lms_url(url));
    Some(LmsCourse {
        id: course_id,
        fullname: fullname.chars().take(1_000).collect(),
        shortname: shortname.chars().take(255).collect(),
        idnumber: named("idnumber").to_owned(),
        coursecategory: id(record, "coursecategory").unwrap_or(0),
        viewurl: viewurl
            .map_or_else(|| format!("{LMS_WWWROOT}/course/view.php?id={course_id}"), str::to_owned),
        hidden: flag(record, "hidden", false),
    })
}

/// The grid's meetings and unscheduled courses, of the enrolled `courses`
/// only; `None` for a grid no timetable is as large as.
fn place_courses(mut grid: TimetableGrid, courses: &HashSet<u64>) -> Option<LmsTimetable> {
    if grid.slots.len() > MAX_SLOTS {
        return None;
    }
    let term = grid.term();
    grid.slots.retain(|slot| courses.contains(&slot.course));
    grid.unscheduled.retain(|id| courses.contains(id));
    grid.unscheduled.truncate(MAX_UNSCHEDULED);

    Some(LmsTimetable {
        term,
        meetings: aggregate_slots(&grid.slots),
        unscheduled: grid.unscheduled,
    })
}

/// Each course's weekly meetings: periods that follow one another on a day
/// are one meeting.
fn aggregate_slots(slots: &[Slot]) -> HashMap<u64, Vec<Value>> {
    let mut by_course: HashMap<u64, BTreeMap<u8, Vec<u8>>> = HashMap::new();
    for slot in slots {
        let days = by_course.entry(slot.course).or_default();
        days.entry(slot.day).or_default().push(slot.period);
    }

    by_course
        .into_iter()
        .map(|(course, days)| {
            let meetings = days
                .into_iter()
                .flat_map(|(day, periods)| {
                    let runs = consecutive_runs(periods).into_iter();
                    runs.map(move |(start, end)| json!({"day": day, "periods": [start, end]}))
                })
                .collect();
            (course, meetings)
        })
        .collect()
}

/// The first and last of each run of consecutive `periods`, in order.
fn consecutive_runs(mut periods: Vec<u8>) -> Vec<(u8, u8)> {
    periods.sort_unstable();
    periods.dedup();
    let mut runs: Vec<(u8, u8)> = Vec::new();
    for period in periods {
        match runs.last_mut() {
            Some((_, end)) if period == *end + 1 => *end = period,
            _ => runs.push((period, period)),
        }
    }
    runs
}

#[cfg(test)]
#[path = "../tests/school__moodle__enrolment.rs"]
mod tests;
