//! The room a person gives one meeting slot of a school course, kept in the
//! course's overlay as `rooms` (`MeetingRoomOverride`). The school's own room
//! keeps updating underneath and shows again once the override is cleared or
//! set back to it.
use serde_json::{json, Value};

use crate::data::DataError;
use crate::rooms::RoomTable;

/// The school gives a course one meeting per quarter, weekday and periods.
fn same_slot(a: &Value, b: &Value) -> bool {
    ["termIds", "days", "periods"]
        .iter()
        .all(|key| a[key] == b[key])
}

/// Shows the person's room on each overridden meeting of a read-model course
/// and keeps the school's room beside it as `schoolRoom`.
pub(crate) fn apply(course: &mut Value) {
    let entries = super::array(&course["overrides"], "rooms").to_vec();
    for meeting in course["meetings"].as_array_mut().into_iter().flatten() {
        if let Some(entry) = entries.iter().find(|entry| same_slot(meeting, entry)) {
            meeting["schoolRoom"] = meeting["room"].take();
            meeting["room"] = entry["room"].clone();
        }
    }
}

/// The course's overrides after its form is saved. `rows` are the form's
/// meetings, which must be those of the read-model `course`: only their rooms
/// are the person's to set. A room cleared or set back to the school's drops
/// its override. One for a slot the school no longer lists stays, unseen, until
/// the school lists it again. `Value::Null` when none is left.
pub(crate) fn edited(
    course: &Value,
    rows: &[Value],
    table: &RoomTable,
) -> Result<Value, DataError> {
    let refused = || {
        DataError::conflict(
            "the school sets this course's class times; only their rooms can be edited",
        )
    };
    let meetings = super::array(course, "meetings");
    if rows.len() != meetings.len() {
        return Err(refused());
    }
    let mut entries = super::array(&course["overrides"], "rooms").to_vec();
    for meeting in meetings {
        let row = rows
            .iter()
            .find(|row| same_slot(meeting, row))
            .ok_or_else(refused)?;
        entries.retain(|entry| !same_slot(meeting, entry));
        let school = super::text(meeting, "schoolRoom")
            .unwrap_or_else(|| super::text_or_empty(meeting, "room"));
        let room = super::text_or_empty(row, "room").trim();
        if !room.is_empty() && !table.same(room, school) {
            entries.push(json!({
                "termIds": meeting["termIds"], "days": meeting["days"],
                "periods": meeting["periods"], "room": room,
            }));
        }
    }
    Ok((!entries.is_empty()).then_some(entries).into())
}
