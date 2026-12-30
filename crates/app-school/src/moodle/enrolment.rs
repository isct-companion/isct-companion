//! `lms.enrolment`: the enrolled courses and the timetable grids that place
//! them.
use super::fields::pick;
use crate::pages::SchoolParseError;
use app_rules::school::lms::{
    decode_entities, id_of, lms_url, LmsCourse, LmsEnrolment, LmsTimetable, LMS_WWWROOT,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const MAX_COURSES: usize = 500;
const MAX_GRIDS: usize = 80;

pub(crate) fn course_row(course: &Value) -> Value {
    pick(
        course,
        &[
            "id",
            "fullname",
            "shortname",
            "idnumber",
            "coursecategory",
            "startdate",
            "enddate",
            "viewurl",
            "hidden",
        ],
    )
}

/// The academic year in a shortname's `[2026]` suffix.
pub(crate) fn course_year(course: &Value) -> Option<i32> {
    let shortname = course.get("shortname").and_then(Value::as_str)?.trim_end();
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
pub(crate) fn validate_enrolment(raw: Value) -> Result<LmsEnrolment, SchoolParseError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw {
        #[serde(default)]
        language: String,
        #[serde(default)]
        courses: Vec<Value>,
        #[serde(default)]
        timetables: Vec<Value>,
    }
    let raw: Raw = serde_json::from_value(raw).map_err(|_| "LMS enrolment has an invalid shape")?;
    if raw.courses.len() > MAX_COURSES || raw.timetables.len() > MAX_GRIDS {
        return Err("LMS enrolment exceeds a collection limit".into());
    }
    let mut ids = HashSet::new();
    let mut courses = Vec::with_capacity(raw.courses.len());
    for value in raw.courses {
        // Only a record without an id fails the key: one odd name or link
        // must not keep the whole course list from ever committing.
        let mut course = serde_json::from_value::<LmsCourse>(value)
            .ok()
            .filter(|course| course.id != 0)
            .ok_or("LMS enrolment lists a course without an id")?;
        if !ids.insert(course.id) {
            continue;
        }
        if course.fullname.trim().is_empty() {
            course.fullname = course.shortname.clone();
        }
        course.fullname = decode_entities(&course.fullname)
            .chars()
            .take(1_000)
            .collect();
        course.shortname = course.shortname.chars().take(255).collect();
        if !lms_url(&course.viewurl) {
            course.viewurl = format!("{LMS_WWWROOT}/course/view.php?id={}", course.id);
        }
        courses.push(course);
    }
    let mut timetables = Vec::with_capacity(raw.timetables.len());
    for grid in &raw.timetables {
        timetables.push(parse_timetable(grid, &ids).ok_or("LMS timetable grid is unreadable")?);
    }
    Ok(LmsEnrolment {
        language: raw.language,
        courses,
        timetables,
    })
}

fn parse_timetable(raw: &Value, courses: &HashSet<u64>) -> Option<LmsTimetable> {
    let year = raw
        .get("year")?
        .as_u64()
        .filter(|year| (2000..2100).contains(year))?;
    let quarter = raw
        .get("quarter")?
        .as_str()?
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|quarter| (1..=4).contains(quarter))?;
    let slots = raw.get("slots")?.as_array()?;
    if slots.len() > 500 {
        return None;
    }
    let mut cells = Vec::new();
    for slot in slots {
        let course = id_of(slot.get("courseId"))?;
        let day = slot
            .get("day")?
            .as_u64()
            .filter(|day| (1..=7).contains(day))? as u8;
        let period = slot
            .get("period")?
            .as_u64()
            .filter(|period| (1..=12).contains(period))? as u8;
        if courses.contains(&course) {
            cells.push((course, day, period));
        }
    }
    let unscheduled = raw
        .get("unscheduled")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|id| id_of(Some(id)))
                .filter(|id| courses.contains(id))
                .take(200)
                .collect()
        })
        .unwrap_or_default();
    Some(LmsTimetable {
        term: format!("{year}-{quarter}Q"),
        meetings: aggregate_slots(&cells),
        unscheduled,
    })
}

fn aggregate_slots(cells: &[(u64, u8, u8)]) -> HashMap<u64, Vec<Value>> {
    let mut by_course: HashMap<u64, std::collections::BTreeMap<u8, Vec<u8>>> = HashMap::new();
    for &(course, day, period) in cells {
        by_course
            .entry(course)
            .or_default()
            .entry(day)
            .or_default()
            .push(period);
    }
    by_course
        .into_iter()
        .map(|(course, days)| {
            let mut meetings = Vec::new();
            for (day, mut periods) in days {
                periods.sort_unstable();
                periods.dedup();
                let mut start = periods[0];
                let mut end = start;
                for &period in &periods[1..] {
                    if period == end + 1 {
                        end = period;
                    } else {
                        meetings.push(json!({"day": day, "periods": [start, end]}));
                        start = period;
                        end = period;
                    }
                }
                meetings.push(json!({"day": day, "periods": [start, end]}));
            }
            (course, meetings)
        })
        .collect()
}

#[cfg(test)]
#[path = "../tests/school__moodle__enrolment.rs"]
mod tests;
