//! The rooms of the person's courses. The syllabus, read through Isct-Data's
//! catalog, is their one source; what a newer one names otherwise is a change
//! the reminder plan tells.
use crate::error::RuleError;
use crate::rooms::RoomTable;
use crate::text::locale::{pick, ContentLanguage};
use crate::workspace::dates::Term;
use crate::workspace::records::{array, enrolled, text_or_empty as text, visible};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

/// How long a change is worth telling, e.g. once notifications are allowed.
/// Shorter than the reminder log keeps a delivered key.
pub(crate) const ROOM_CHANGE_DAYS: i64 = 2;

/// The rooms one catalog write changed for an offering.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomChange {
    pub offering_id: String,
    pub changed_at: DateTime<Utc>,
    /// The rooms of each changed slot before and after (`slot_rooms`).
    pub rooms: Vec<(String, String)>,
}

impl RoomChange {
    /// The changes that name another room by `table`. One kept before there
    /// was a table, or before it could read a spelling, may turn out to be none.
    pub(crate) fn told<'a>(
        &'a self,
        table: &'a RoomTable,
    ) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.rooms
            .iter()
            .map(|(old, new)| (old.as_str(), new.as_str()))
            .filter(|(old, new)| !table.same(old, new))
    }
}

/// The courses the person takes in the current or the next quarter: whose
/// room changes are kept, and still told when the notice goes out. One they
/// only plan or have withdrawn from is none of them.
pub fn taken_courses(workspace: &Value) -> Result<Vec<&Value>, RuleError> {
    let current = Term::parse(text(workspace, "currentTerm")).map_err(|e| e.to_string())?;
    let terms = [current, current.next()].map(|term| term.to_string());
    let ids: BTreeSet<_> = array(workspace, "memberships")
        .iter()
        .filter(|row| enrolled(row) && terms.iter().any(|term| term == text(row, "termId")))
        .map(|row| text(row, "courseId"))
        .collect();
    Ok(array(workspace, "courses")
        .iter()
        .filter(|row| visible(row) && ids.contains(text(row, "id")))
        .collect())
}

/// The rooms that differ between two versions of an offering, for the slots
/// both have, intensive and unscheduled ones too. A slot without a room
/// (mostly live online) has none to name on one side, so it is no room change.
pub fn changed_rooms(table: &RoomTable, old: &Value, new: &Value) -> Vec<(String, String)> {
    let mut changed = Vec::new();
    for (slot, before) in slots(old) {
        let pair = (before, slot_rooms(new, slot));
        if !pair.0.is_empty()
            && !pair.1.is_empty()
            && !table.same(&pair.0, &pair.1)
            && !changed.contains(&pair)
        {
            changed.push(pair);
        }
    }
    changed
}

fn same_catalog_slot(a: &Value, b: &Value) -> bool {
    ["kind", "label", "day", "periods"]
        .iter()
        .all(|field| a[field] == b[field])
}

/// One row per syllabus slot, in school order, even when each room has its own row.
pub(crate) fn slots(offering: &Value) -> impl Iterator<Item = (&Value, String)> {
    let rows = array(offering, "schedule");
    rows.iter().enumerate().filter_map(move |(i, slot)| {
        if rows[..i].iter().any(|other| same_catalog_slot(other, slot)) {
            return None;
        }
        Some((slot, slot_rooms(offering, slot)))
    })
}

fn slot_rooms(offering: &Value, slot: &Value) -> String {
    let mut rooms = Vec::new();
    for room in array(offering, "schedule")
        .iter()
        .filter(|entry| same_catalog_slot(entry, slot))
        .filter_map(printed_room)
    {
        if !rooms.contains(&room) {
            rooms.push(room);
        }
    }
    rooms.join(", ")
}

/// The rooms `offering` names for slots without a weekly time, as the
/// syllabus prints them.
pub fn untimed_rooms(offering: &Value) -> Vec<String> {
    array(offering, "schedule")
        .iter()
        .filter(|entry| entry["kind"] != "weekly")
        .filter_map(printed_room)
        .map(str::to_owned)
        .collect()
}

/// The room of a catalog schedule entry. The syllabus prints it in Japanese
/// only, so it reads the same in every content language.
pub fn printed_room(entry: &Value) -> Option<&str> {
    pick(entry.get("room"), ContentLanguage::Ja)
}

/// A weekly catalog slot on the registration slot's day with a period in
/// common.
#[cfg(debug_assertions)]
pub fn same_slot(entry: &Value, slot: &Value) -> bool {
    const DAYS: [&str; 7] = ["月", "火", "水", "木", "金", "土", "日"];
    let span = |row: &Value| {
        let periods = array(row, "periods").iter().filter_map(Value::as_u64);
        periods.clone().min().zip(periods.max())
    };
    let day = DAYS
        .iter()
        .zip(1..)
        .find(|(day, _)| **day == text(slot, "day"));
    entry["kind"] == "weekly"
        && day.is_some_and(|(_, day)| entry["day"].as_u64() == Some(day))
        && span(entry)
            .zip(span(slot))
            .is_some_and(|((from, to), (start, end))| start <= to && from <= end)
}
