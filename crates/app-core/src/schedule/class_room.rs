//! The room the person gives a class, every week or this once.
//!
//! Every week, their own course takes it in its meeting. A school course keeps
//! the school's meetings: its overlay holds the person's room per weekly slot
//! (`rooms`, `MeetingRoomOverride`) with the school's room at that time
//! (`base`). Whether the school changed the room since is told by comparing
//! the three each time, as for a corrected exam. Once, the room joins the
//! session's other changes (`scheduleOverrides`).
use super::occurrence::{session_with, weekly_meeting};
use super::{array, text, text_or_empty, visible_by_id, ScheduleError};
use crate::merge::{three_way, Changed};
use crate::rooms::{RoomTable, Rooms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// What the form for a class's room opens with.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ClassRoom {
    /// The room as the school prints it or the person typed it.
    pub room: String,
    /// The class meets weekly, so the room can be set for every week.
    pub every_week: bool,
    /// The form opens on this class alone: it has a room of its own already,
    /// or is no weekly class.
    pub once: bool,
    /// The school's room for the slot, as shown; none for the person's own
    /// course and where the school gives none. An empty form follows it.
    pub school_room: Option<String>,
    /// Set while the weekly room waits for the person's decision.
    pub conflict: Option<RoomConflict>,
}

/// The school changed a room after the person set their own. Their room stays
/// until they set one again, be it the same; both as shown.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RoomConflict {
    pub room: String,
    pub school_room: String,
}

/// What names a weekly slot of a school course, `2026-3Q:1:5-6`: the school
/// gives a course one meeting per quarter, weekday and periods.
fn slot_key(meeting: &Value) -> Option<String> {
    let term = array(meeting, "termIds").first()?.as_str()?;
    let day = array(meeting, "days").first()?.as_u64()?;
    let periods = array(meeting, "periods");
    let (from, to) = (periods.first()?.as_u64()?, periods.last()?.as_u64()?);
    Some(format!("{term}:{day}:{from}-{to}"))
}

fn is_own(course: &Value) -> bool {
    course["source"]["provider"] == "manual"
}

fn overrides(course: &Value) -> &[Value] {
    array(&course["overrides"], "rooms")
}

/// The school's room of a read-model meeting, whoever's room it shows.
pub(super) fn school_room(meeting: &Value) -> &str {
    text(meeting, "schoolRoom").unwrap_or_else(|| text_or_empty(meeting, "room"))
}

/// Shows the person's room on each overridden meeting of a read-model course
/// and keeps the school's beside it as `schoolRoom`.
pub(crate) fn apply(course: &mut Value) {
    let entries = overrides(course).to_vec();
    if entries.is_empty() {
        return;
    }
    for meeting in course["meetings"].as_array_mut().into_iter().flatten() {
        let slot = slot_key(meeting);
        let own = entries
            .iter()
            .find(|entry| slot.is_some() && text(entry, "slot") == slot.as_deref());
        if let Some(own) = own {
            meeting["schoolRoom"] = meeting["room"].take();
            meeting["room"] = own["room"].clone();
        }
    }
}

/// The school's change since the person set this meeting's room.
pub(super) fn conflict(course: &Value, meeting: &Value, rooms: &Rooms) -> Option<RoomConflict> {
    let theirs = text(meeting, "schoolRoom")?;
    let slot = slot_key(meeting)?;
    let own = overrides(course)
        .iter()
        .find(|entry| text(entry, "slot") == Some(slot.as_str()))?;
    let mine = text_or_empty(own, "room");
    let [base, own, school] =
        [text_or_empty(own, "base"), mine, theirs].map(|raw| rooms.table().identity(raw));
    (three_way(&base, &own, &school) == Changed::Conflict).then(|| RoomConflict {
        room: rooms.label(mine),
        school_room: rooms.label(theirs),
    })
}

/// The form for the class session `key` names.
pub(super) fn class_room(
    workspace: &Value,
    rooms: &Rooms,
    key: &str,
) -> Result<ClassRoom, ScheduleError> {
    let change = super::exams::existing_override(workspace, key);
    let session = session_with(workspace, rooms, key, change)?.ok_or_else(no_class)?;
    let weekly = weekly_meeting(workspace, rooms, key)?
        .filter(|(course, meeting)| is_own(course) || slot_key(meeting).is_some());
    let once = weekly.is_none() || change.is_some_and(|change| text(change, "room").is_some());
    let school = weekly.as_ref().filter(|(course, _)| !is_own(course));
    Ok(ClassRoom {
        room: session.room,
        every_week: weekly.is_some(),
        once,
        school_room: school
            .map(|(_, meeting)| rooms.label(school_room(meeting)))
            .filter(|room| !room.is_empty()),
        conflict: school
            .filter(|_| !once)
            .and_then(|(course, meeting)| conflict(course, meeting, rooms)),
    })
}

/// Where a room set for every week is stored.
pub(crate) enum WeeklyRoom {
    /// The whole meetings of the person's own course.
    Own { course_id: String, meetings: Value },
    /// The `rooms` of a school course's overlay, null when none is left.
    Overlay { course_id: String, rooms: Value },
}

/// What storing `room` for every week of the class `key` names writes. On a
/// school course the school's own room, or none, follows the school again; any
/// other is kept with the school's room of now, which settles a conflict.
pub(crate) fn weekly_room(
    workspace: &Value,
    rooms: &Rooms,
    key: &str,
    room: &str,
) -> Result<WeeklyRoom, ScheduleError> {
    let (course, meeting) = weekly_meeting(workspace, rooms, key)?.ok_or_else(no_class)?;
    let course_id = text_or_empty(&course, "id").to_owned();
    if is_own(&course) {
        // The session's course holds the meetings of one quarter only.
        let stored = visible_by_id(workspace, "courses", &course_id).ok_or_else(no_class)?;
        let mut meetings = stored["meetings"].clone();
        for stored in meetings.as_array_mut().into_iter().flatten() {
            if *stored == meeting {
                stored["room"] = room.into();
            }
        }
        return Ok(WeeklyRoom::Own {
            course_id,
            meetings,
        });
    }
    let slot = slot_key(&meeting).ok_or_else(no_class)?;
    let base = school_room(&meeting);
    let mut entries: Vec<_> = overrides(&course)
        .iter()
        .filter(|entry| text(entry, "slot") != Some(slot.as_str()))
        .cloned()
        .collect();
    if differs(rooms.table(), room, base) {
        entries.push(json!({"slot": slot, "room": room, "base": base}));
    }
    Ok(WeeklyRoom::Overlay {
        course_id,
        rooms: (!entries.is_empty()).then_some(entries).into(),
    })
}

/// Whether the person's `room` says anything `usual` does not.
pub(super) fn differs(table: &RoomTable, room: &str, usual: &str) -> bool {
    !room.is_empty() && !table.same(room, usual)
}

pub(super) fn no_class() -> ScheduleError {
    ScheduleError::InvalidInput("This class has no room to set.".into())
}
