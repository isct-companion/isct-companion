//! The room a person gives one weekly slot of a school course, kept in the
//! course's overlay as `rooms` (`MeetingRoomOverride`) with the school's room
//! at that time (`base`). Nothing else is stored: whether the school changed
//! the room since is told by comparing the three rooms each time
//! (`crate::merge::three_way`), as for a corrected exam.
use super::course_detail::RoomConflict;
use super::occurrence::RoomSlot;
use super::{array, text, text_or_empty};
use crate::data::DataError;
use crate::merge::{three_way, Changed};
use crate::rooms::{RoomTable, Rooms};
use serde_json::{json, Value};

/// The slot of a school course's meeting; none on the person's own course,
/// whose form holds its rooms.
pub(super) fn room_slot(course: &Value, meeting: &Value) -> Option<RoomSlot> {
    if course["source"]["provider"] == "manual" {
        return None;
    }
    Some(RoomSlot {
        slot: slot_key(meeting)?,
        room: text_or_empty(meeting, "room").into(),
        school_room: school_room(meeting).into(),
    })
}

/// What names a slot, `2026-3Q:1:5-6`: the school gives a course one meeting
/// per quarter, weekday and periods. None for a meeting without these.
pub(super) fn slot_key(meeting: &Value) -> Option<String> {
    let term = array(meeting, "termIds").first()?.as_str()?;
    let day = array(meeting, "days").first()?.as_u64()?;
    let periods = array(meeting, "periods");
    let (from, to) = (periods.first()?.as_u64()?, periods.last()?.as_u64()?);
    Some(format!("{term}:{day}:{from}-{to}"))
}

/// The quarter, weekday and first and last period a key names.
fn read_key(key: &str) -> Option<(&str, u8, [u8; 2])> {
    let (term, slot) = key.split_once(':')?;
    let (day, periods) = slot.split_once(':')?;
    let (from, to) = periods.split_once('-')?;
    Some((
        term,
        day.parse().ok()?,
        [from.parse().ok()?, to.parse().ok()?],
    ))
}

fn meeting_at<'a>(course: &'a Value, slot: &str) -> Option<&'a Value> {
    array(course, "meetings")
        .iter()
        .find(|meeting| slot_key(meeting).as_deref() == Some(slot))
}

/// The school's room of a read-model meeting, whoever's room it shows.
pub(super) fn school_room(meeting: &Value) -> &str {
    text(meeting, "schoolRoom").unwrap_or_else(|| text_or_empty(meeting, "room"))
}

/// Shows the person's room on each overridden meeting of a read-model course
/// and keeps the school's beside it as `schoolRoom`.
pub(crate) fn apply(course: &mut Value) {
    let entries = array(&course["overrides"], "rooms").to_vec();
    for meeting in course["meetings"].as_array_mut().into_iter().flatten() {
        let slot = slot_key(meeting);
        if let Some(entry) = entries
            .iter()
            .find(|entry| slot.is_some() && text(entry, "slot") == slot.as_deref())
        {
            meeting["schoolRoom"] = meeting["room"].take();
            meeting["room"] = entry["room"].clone();
        }
    }
}

/// The person's rooms the school moved away from: it now gives the slot a room
/// that is neither the one they changed nor theirs, or no longer lists the
/// slot in a quarter the course is still in (`terms`).
pub(super) fn conflicts(course: &Value, terms: &[String], rooms: &Rooms) -> Vec<RoomConflict> {
    array(&course["overrides"], "rooms")
        .iter()
        .filter_map(|entry| {
            let slot = text(entry, "slot")?;
            let (term, day, periods) = read_key(slot)?;
            let mine = text_or_empty(entry, "room");
            let school_room = match meeting_at(course, slot) {
                Some(meeting) => {
                    let theirs = school_room(meeting);
                    let [base, own, school] = [text_or_empty(entry, "base"), mine, theirs]
                        .map(|raw| rooms.table().identity(raw));
                    if three_way(&base, &own, &school) != Changed::Conflict {
                        return None;
                    }
                    Some(rooms.label(theirs))
                }
                None if terms.iter().any(|placed| placed == term) => None,
                None => return None,
            };
            Some(RoomConflict {
                slot: slot.into(),
                term: term.into(),
                day,
                periods,
                room: rooms.label(mine),
                school_room,
            })
        })
        .collect()
}

/// The course's overrides after `edits`, the `{slot, room, base}` the person
/// decided in its form; every other slot keeps what it had. `base` is the
/// school's room they saw, absent for a slot it no longer lists: a decision
/// made against another is refused, as the person has not seen the change. The
/// school's own room, or none, drops the override; any other is kept with that
/// base, which settles a conflict. `Value::Null` when none is left.
pub(crate) fn edited(
    course: &Value,
    edits: &[Value],
    table: &RoomTable,
) -> Result<Value, DataError> {
    let mut entries = array(&course["overrides"], "rooms").to_vec();
    for edit in edits {
        let slot = text_or_empty(edit, "slot");
        let room = text_or_empty(edit, "room").trim();
        let now = meeting_at(course, slot).map(school_room);
        let seen = match (text(edit, "base"), now) {
            (Some(base), Some(now)) => table.same(base, now),
            (None, None) => room.is_empty(),
            _ => false,
        };
        if !seen {
            return Err(DataError::conflict(
                "the school changed this class since the form showed it",
            ));
        }
        entries.retain(|entry| text(entry, "slot") != Some(slot));
        if let Some(base) = now.filter(|now| !room.is_empty() && !table.same(room, now)) {
            entries.push(json!({"slot": slot, "room": room, "base": base}));
        }
    }
    Ok((!entries.is_empty()).then_some(entries).into())
}
