//! The room a person gives one meeting slot of a school course, kept in the
//! course's overlay as `rooms` (`MeetingRoomOverride`). The school's own room
//! keeps updating underneath and shows again once the override is cleared or
//! set back to it.
use serde_json::{json, Value};

use super::rooms::rooms;
use crate::data::DataError;

fn same_room(left: &str, right: &str) -> bool {
    left.trim() == right.trim() || {
        let left = rooms(left);
        !left.is_empty() && left == rooms(right)
    }
}

fn numbers(value: &Value, key: &str) -> Vec<u64> {
    let mut out: Vec<u64> = super::array(value, key)
        .iter()
        .filter_map(Value::as_u64)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn terms(value: &Value) -> Vec<&str> {
    super::array(value, "termIds")
        .iter()
        .filter_map(Value::as_str)
        .collect()
}

/// The room the school gives a read-model meeting, overridden or not.
fn school_room(meeting: &Value) -> &str {
    super::text(meeting, "schoolRoom").unwrap_or_else(|| super::text_or_empty(meeting, "room"))
}

/// Whether `entry` (an override or a form row) is for `meeting`'s slot: the
/// same weekdays, the same periods (or, with no periods, the same clocks), and
/// a shared quarter when the entry names quarters. A quarter in common, not the
/// whole set, so a slot the LMS later splits or joins across quarters keeps
/// its room.
fn same_slot(meeting: &Value, entry: &Value) -> bool {
    let days = numbers(entry, "days");
    if days.is_empty() || days != numbers(meeting, "days") {
        return false;
    }
    let quarters = terms(entry);
    if !quarters.is_empty() {
        let held = terms(meeting);
        if !held.is_empty() && !held.iter().any(|term| quarters.contains(term)) {
            return false;
        }
    }
    let (periods, meeting_periods) = (numbers(entry, "periods"), numbers(meeting, "periods"));
    if !periods.is_empty() || !meeting_periods.is_empty() {
        return periods == meeting_periods;
    }
    ["startTime", "endTime"]
        .iter()
        .all(|key| super::text(entry, key) == super::text(meeting, key))
}

/// Whether `entry` is for `meeting`. An entry that names a school room is only
/// for the meeting the school puts there.
fn is_for(meeting: &Value, entry: &Value) -> bool {
    same_slot(meeting, entry)
        && super::text(entry, "schoolRoom").is_none_or(|room| same_room(room, school_room(meeting)))
}

/// Shows the person's room on each overridden meeting of a read-model course
/// whose `room` is already the school's room in the content language, and
/// keeps the school's room beside it as `schoolRoom`.
pub(crate) fn apply(course: &mut Value) {
    let Some(entries) = course
        .pointer("/overrides/rooms")
        .and_then(Value::as_array)
        .cloned()
    else {
        return;
    };
    for meeting in course["meetings"].as_array_mut().into_iter().flatten() {
        let Some(entry) = entries.iter().find(|entry| is_for(meeting, entry)) else {
            continue;
        };
        let school = school_room(meeting).to_owned();
        meeting["room"] = entry["room"].clone();
        meeting["schoolRoom"] = school.into();
    }
}

/// The course's overrides after its form is saved. `course` is the read-model
/// course being edited and `rows` the form's meetings, which must be the
/// school's: only their rooms are the person's to set. A room set back to the
/// school's, or cleared, drops the override; so does a slot the school no
/// longer lists in a quarter the course still has. `Value::Null` when nothing
/// is left.
pub(crate) fn edited(course: &Value, rows: &[Value]) -> Result<Value, DataError> {
    let meetings = super::array(course, "meetings");
    let mut entries = course
        .pointer("/overrides/rooms")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut left: Vec<&Value> = meetings
        .iter()
        .filter(|meeting| !numbers(meeting, "days").is_empty())
        .collect();
    let mut added = Vec::new();
    for row in rows {
        let at = left
            .iter()
            .position(|meeting| is_for(meeting, row))
            .ok_or_else(not_the_schools)?;
        let meeting = left.remove(at);
        entries.retain(|entry| !is_for(meeting, entry));
        let school = school_room(meeting);
        let room = super::text_or_empty(row, "room").trim();
        if room.is_empty() || same_room(room, school) {
            continue;
        }
        let mut entry = json!({"days": meeting["days"], "room": room});
        if numbers(meeting, "periods").is_empty() {
            entry["startTime"] = meeting["startTime"].clone();
            entry["endTime"] = meeting["endTime"].clone();
        } else {
            entry["periods"] = meeting["periods"].clone();
        }
        if !terms(meeting).is_empty() {
            entry["termIds"] = meeting["termIds"].clone();
        }
        // The school lists a class held in several rooms once per room.
        if meetings
            .iter()
            .any(|other| same_slot(other, &entry) && !same_room(school_room(other), school))
        {
            entry["schoolRoom"] = school.into();
        }
        added.push(entry);
    }
    if !left.is_empty() {
        return Err(not_the_schools());
    }
    let held: Vec<&str> = meetings.iter().flat_map(terms).collect();
    entries.retain(|entry| {
        let quarters = terms(entry);
        !quarters.is_empty() && quarters.iter().any(|term| !held.contains(term))
    });
    entries.extend(added);
    Ok(if entries.is_empty() {
        Value::Null
    } else {
        Value::Array(entries)
    })
}

fn not_the_schools() -> DataError {
    DataError::conflict("the school sets this course's class times; only their rooms can be edited")
}
