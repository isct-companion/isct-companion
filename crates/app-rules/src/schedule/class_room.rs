//! The room the person gives a class: every class of the course, every week
//! of this class's slot, or this once.
//!
//! For every week, their own course takes it in its meetings. A school course keeps
//! the school's meetings: its overlay holds the person's room per weekly slot
//! (`rooms`, `MeetingRoomOverride`) with the school's room at that time
//! (`base`). Whether the school changed the room since is told by comparing
//! the three each time, as for a corrected exam. Once, the room joins the
//! session's other changes (`scheduleOverrides`).
use crate::error::RuleError;
use crate::rooms::{RoomTable, Rooms};
use crate::schedule::exams::existing_override;
use crate::schedule::occurrence::{session_with, weekly_meeting};
use crate::text::merge::{three_way, Changed};
use crate::workspace::records::{array, text, text_or_empty, visible_by_id};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Which classes a room is set for.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum RoomScope {
    /// Every weekly class of the course.
    Course,
    /// Every week of this class's weekday and time.
    Slot,
    /// This class alone.
    Once,
}

/// The weekday and time a slot's choice names.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RoomSlot {
    /// 1 = Monday … 7 = Sunday.
    pub day: u8,
    /// The first and last teaching period; none for a time of its own.
    pub periods: Option<[u8; 2]>,
    pub start_time: String,
    pub end_time: String,
}

/// What the form for a class's room opens with.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ClassRoom {
    /// The room as the school prints it or the person typed it.
    pub room: String,
    /// The choices to offer, in order: every class only where the course has
    /// more than one weekly slot, and this class alone always.
    pub scopes: Vec<RoomScope>,
    /// The choice the form opens on: this class alone when it has a room of
    /// its own already, else its slot.
    pub scope: RoomScope,
    /// The weekday and time of `RoomScope::Slot`.
    pub slot: Option<RoomSlot>,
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
pub(crate) fn school_room(meeting: &Value) -> &str {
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
pub(crate) fn conflict(course: &Value, meeting: &Value, rooms: &Rooms) -> Option<RoomConflict> {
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
pub(crate) fn class_room(
    workspace: &Value,
    rooms: &Rooms,
    key: &str,
) -> Result<ClassRoom, RuleError> {
    let change = existing_override(workspace, key);
    let session = session_with(workspace, rooms, key, change)?.ok_or_else(no_class)?;
    let weekly = weekly_meeting(workspace, rooms, key)?
        .filter(|(course, meeting)| is_own(course) || slot_key(meeting).is_some());
    let once = weekly.is_none() || change.is_some_and(|change| text(change, "room").is_some());
    let school = weekly.as_ref().filter(|(course, _)| !is_own(course));
    let mut scopes = Vec::new();
    if let Some((course, _)) = &weekly {
        let id = text_or_empty(course, "id");
        let stored = visible_by_id(workspace, "courses", id).unwrap_or(course);
        if weekly_meetings(stored).count() > 1 {
            scopes.push(RoomScope::Course);
        }
        scopes.push(RoomScope::Slot);
    }
    scopes.push(RoomScope::Once);
    // The slot as the course holds it: a class moved to another day, or held
    // on a replacement day, still names its own weekday.
    let slot = weekly.as_ref().and_then(|(_, meeting)| {
        let small = |value: Option<&Value>| u8::try_from(value?.as_u64()?).ok();
        let periods = array(meeting, "periods");
        Some(RoomSlot {
            day: small(array(meeting, "days").first())?,
            periods: small(periods.first())
                .zip(small(periods.last()))
                .map(|(a, b)| [a, b]),
            start_time: session.start_time.clone(),
            end_time: session.end_time.clone(),
        })
    });
    Ok(ClassRoom {
        slot,
        room: session.room,
        scopes,
        scope: if once {
            RoomScope::Once
        } else {
            RoomScope::Slot
        },
        school_room: school
            .map(|(_, meeting)| rooms.label(school_room(meeting)))
            .filter(|room| !room.is_empty()),
        conflict: school
            .filter(|_| !once)
            .and_then(|(course, meeting)| conflict(course, meeting, rooms)),
    })
}

/// Where a room set for every week is stored.
pub enum WeeklyRoom {
    /// The whole meetings of the person's own course.
    Own { course_id: String, meetings: Value },
    /// The `rooms` of a school course's overlay, null when none is left.
    Overlay { course_id: String, rooms: Value },
}

/// The weekly meetings of a course: all of the person's own, and those of a
/// school course the school names a slot by.
fn weekly_meetings(course: &Value) -> impl Iterator<Item = &Value> {
    let own = is_own(course);
    array(course, "meetings")
        .iter()
        .filter(move |meeting| own || slot_key(meeting).is_some())
}

/// What storing `room` for the weekly classes `scope` names, from the class
/// `key` names, writes: its slot, or every slot of its course. On a school
/// course the school's own room, or none, follows the school again; any other
/// is kept with the school's room of now, which settles a conflict.
pub fn weekly_room(
    workspace: &Value,
    rooms: &Rooms,
    key: &str,
    room: &str,
    scope: RoomScope,
) -> Result<WeeklyRoom, RuleError> {
    let (course, meeting) = weekly_meeting(workspace, rooms, key)?.ok_or_else(no_class)?;
    let course_id = text_or_empty(&course, "id").to_owned();
    // The session's course holds the meetings of one quarter only.
    let stored = visible_by_id(workspace, "courses", &course_id).ok_or_else(no_class)?;
    let chosen = |candidate: &Value| scope == RoomScope::Course || *candidate == meeting;
    if is_own(&course) {
        let mut meetings = stored["meetings"].clone();
        for stored in meetings.as_array_mut().into_iter().flatten() {
            if chosen(stored) {
                stored["room"] = room.into();
            }
        }
        return Ok(WeeklyRoom::Own {
            course_id,
            meetings,
        });
    }
    let mut entries = overrides(&course).to_vec();
    let mut found = false;
    for meeting in weekly_meetings(stored).filter(|meeting| chosen(meeting)) {
        let (Some(slot), base) = (slot_key(meeting), school_room(meeting)) else {
            continue;
        };
        found = true;
        entries.retain(|entry| text(entry, "slot") != Some(slot.as_str()));
        if differs(rooms.table(), room, base) {
            entries.push(json!({"slot": slot, "room": room, "base": base}));
        }
    }
    if !found {
        return Err(no_class());
    }
    Ok(WeeklyRoom::Overlay {
        course_id,
        rooms: (!entries.is_empty()).then_some(entries).into(),
    })
}

/// Whether the person's `room` says anything `usual` does not.
pub(crate) fn differs(table: &RoomTable, room: &str, usual: &str) -> bool {
    !room.is_empty() && !table.same(room, usual)
}

pub(crate) fn no_class() -> RuleError {
    RuleError::InvalidInput("This class has no room to set.".into())
}
