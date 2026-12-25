//! The trust boundary of the LMS keys: what a transport read, checked and
//! bounded, becomes the record `app_rules::school::lms` defines, or the whole
//! key is rejected. No I/O.
use crate::pages::SchoolParseError;
use app_rules::school::lms::{
    decode_entities, id_of, lms_url, AssignState, LmsAssignStates, LmsCourse, LmsCourseContent,
    LmsDeadlines, LmsEnrolment, LmsHistoryMonth, LmsTimetable, LMS_WWWROOT,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const MAX_COURSES: usize = 500;
const MAX_GRIDS: usize = 80;
const MAX_ITEMS: usize = 5_000;
const MAX_EVENTS: usize = 5_000;
const MAX_STATES: usize = 500;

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

fn decode_fields(value: &mut Value, keys: &[&str]) {
    for key in keys {
        if let Some(Value::String(text)) = value.get_mut(*key) {
            *text = decode_entities(text);
        }
    }
}

fn valid_cm(cm: &Value) -> bool {
    id_of(cm.get("id")).is_some()
        && id_of(cm.get("sectionid")).is_some()
        && cm.get("module").and_then(Value::as_str).is_some()
        && cm.get("name").and_then(Value::as_str).is_some()
        && !cm
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|url| !url.is_empty() && !lms_url(url))
}

fn valid_event(event: &Value) -> bool {
    id_of(event.get("instance")).is_some()
        && id_of(event.get("course").and_then(|course| course.get("id"))).is_some()
        && event.get("timesort").and_then(Value::as_i64).is_some()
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

/// Calendar entries without an activity, a course or a time are site and
/// personal events, not deadlines: they are dropped, not a failure.
fn deadline_events(list: Vec<Value>) -> Vec<Value> {
    list.into_iter()
        .filter(valid_event)
        .map(|mut event| {
            decode_fields(&mut event, &["name", "activityname"]);
            event
        })
        .collect()
}

/// The trust boundary of `lms.deadlines`.
pub(crate) fn validate_deadlines(raw: LmsDeadlines) -> Result<LmsDeadlines, SchoolParseError> {
    if raw.action_events.len() > MAX_EVENTS || raw.dated_events.len() > MAX_EVENTS {
        return Err("LMS deadlines exceed the event limit".into());
    }
    Ok(LmsDeadlines {
        action_events: deadline_events(raw.action_events),
        dated_events: deadline_events(raw.dated_events),
    })
}

/// The trust boundary of `lms.course`: the outline `{section, cm}` of one
/// course. Its modules are the inventory the course's items are marked
/// missing against, so one invalid module rejects the key.
pub(crate) fn validate_course(
    course_id: u64,
    state: Value,
) -> Result<LmsCourseContent, SchoolParseError> {
    let listed = state
        .get("cm")
        .and_then(Value::as_array)
        .ok_or("LMS course outline has no module list")?;
    if listed.len() > MAX_ITEMS {
        return Err("LMS course exceeds the item limit".into());
    }
    let mut modules = Vec::with_capacity(listed.len());
    for cm in listed {
        if !valid_cm(cm) {
            return Err("LMS course outline has an invalid module".into());
        }
        if let Some(posts) = cm.get("forumPosts") {
            let posts = posts.as_array().ok_or("invalid LMS forum post list")?;
            if !posts
                .iter()
                .all(|post| post["sourceUrl"].as_str().is_some_and(lms_url))
            {
                return Err("LMS forum post has an invalid discussion URL".into());
            }
        }
        let mut cm = cm.clone();
        decode_fields(&mut cm, &["name"]);
        modules.push(cm);
    }
    let mut sections = state
        .get("section")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for section in &mut sections {
        decode_fields(section, &["title"]);
        if let Some(id) = id_of(section.get("id")) {
            section["id"] = json!(id);
        }
    }
    Ok(LmsCourseContent {
        course_id,
        sections,
        modules,
    })
}

/// The trust boundary of `lms.assign`: one state per assignment or quiz, as
/// the transport mapped it.
pub(crate) fn validate_assign(
    course_id: u64,
    rows: Vec<Value>,
) -> Result<LmsAssignStates, SchoolParseError> {
    if rows.len() > MAX_STATES {
        return Err("LMS assignment states exceed the limit".into());
    }
    let mut states = HashMap::with_capacity(rows.len());
    for row in &rows {
        let cmid = id_of(row.get("cmid")).ok_or("LMS assignment state has no activity")?;
        let submission = row
            .get("submission")
            .and_then(Value::as_str)
            .filter(|state| matches!(*state, "open" | "submitted" | "graded"))
            .ok_or("LMS assignment state is unknown")?;
        let grade = row
            .get("grade")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|grade| !grade.is_empty() && grade.chars().count() <= 80)
            .map(str::to_string);
        states.insert(
            cmid,
            AssignState {
                submission: submission.to_string(),
                grade,
                accepts_submission: row.get("acceptsSubmission").and_then(Value::as_bool),
                takes_files: row.get("takesFiles").and_then(Value::as_bool),
            },
        );
    }
    Ok(LmsAssignStates { course_id, states })
}

/// The trust boundary of `lms.history`: `month` is `YYYY-MM`.
pub(crate) fn validate_history(
    month: &str,
    events: Vec<Value>,
) -> Result<LmsHistoryMonth, SchoolParseError> {
    let valid = month.len() == 7
        && month.as_bytes()[4] == b'-'
        && month
            .bytes()
            .enumerate()
            .all(|(index, byte)| index == 4 || byte.is_ascii_digit());
    if !valid {
        return Err("LMS history month is malformed".into());
    }
    if events.len() > MAX_EVENTS {
        return Err("LMS history exceeds the event limit".into());
    }
    Ok(LmsHistoryMonth {
        month: month.to_string(),
        events: deadline_events(events),
    })
}

#[cfg(test)]
#[path = "../tests/school__moodle__validate.rs"]
mod tests;
