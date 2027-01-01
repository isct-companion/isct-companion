//! The rooms of the person's courses. The syllabus, read through Isct-Data's
//! catalog, is their one source; what a newer one names otherwise is a change
//! the reminder plan tells.
use crate::error::RuleError;
use crate::rooms::RoomTable;
use crate::schedule::course_scope::enrolments;
use crate::text::locale::ContentLanguage;
use crate::workspace::contracts::{Course, Offering, ScheduleEntry, Workspace};
use crate::workspace::dates::Term;
use crate::workspace::rows;
#[cfg(debug_assertions)]
use crate::workspace::school_records::RegistrationSlot;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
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
pub fn taken_courses(workspace: &Workspace) -> Result<Vec<&Course>, RuleError> {
    let current = Term::parse(&workspace.current_term).map_err(|e| e.to_string())?;
    let terms = [current, current.next()].map(|term| term.to_string());
    let ids: BTreeSet<_> = enrolments(workspace)
        .filter(|row| terms.contains(&row.term_id))
        .map(|row| row.course_id.as_str())
        .collect();
    Ok(rows::visible(&workspace.courses)
        .filter(|course| ids.contains(course.meta.id.as_str()))
        .collect())
}

/// The rooms that differ between two versions of an offering, for the slots
/// both have, intensive and unscheduled ones too. A slot without a room
/// (mostly live online) has none to name on one side, so it is no room change.
pub fn changed_rooms(table: &RoomTable, old: &Offering, new: &Offering) -> Vec<(String, String)> {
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

/// One row per syllabus slot, in school order, even when each room has its own row.
pub(crate) fn slots(offering: &Offering) -> impl Iterator<Item = (&ScheduleEntry, String)> {
    let rows = &offering.schedule;
    rows.iter().enumerate().filter_map(move |(i, slot)| {
        if rows[..i].iter().any(|other| other.same_slot(slot)) {
            return None;
        }
        Some((slot, slot_rooms(offering, slot)))
    })
}

fn slot_rooms(offering: &Offering, slot: &ScheduleEntry) -> String {
    let mut rooms = Vec::new();
    let entries = offering.schedule.iter();
    for room in entries
        .filter(|entry| entry.same_slot(slot))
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
pub fn untimed_rooms(offering: &Offering) -> Vec<String> {
    let entries = offering.schedule.iter();
    entries
        .filter(|entry| !matches!(entry, ScheduleEntry::Weekly { .. }))
        .filter_map(printed_room)
        .map(str::to_owned)
        .collect()
}

/// The room of a catalog schedule entry. The syllabus prints it in Japanese
/// only, so it reads the same in every content language.
pub fn printed_room(entry: &ScheduleEntry) -> Option<&str> {
    entry.room()?.pick(ContentLanguage::Ja)
}

/// A weekly catalog slot on the registration slot's day with a period in
/// common.
#[cfg(debug_assertions)]
pub fn same_slot(entry: &ScheduleEntry, slot: &RegistrationSlot) -> bool {
    const DAYS: [&str; 7] = ["月", "火", "水", "木", "金", "土", "日"];
    let ScheduleEntry::Weekly { day, periods: (from, to), .. } = entry else {
        return false;
    };
    let printed = slot.day.as_deref().unwrap_or_default();
    let on_day = (1..)
        .zip(DAYS)
        .any(|(number, name)| number == *day && name == printed);
    let periods = slot.periods.as_deref().unwrap_or_default().iter();
    let span = periods.clone().min().zip(periods.max());
    on_day && span.is_some_and(|(start, end)| *start <= u64::from(*to) && u64::from(*from) <= *end)
}
