//! The rooms of the person's courses. The syllabus, read through Isct-Data's
//! catalog, is their one source.
//!
//! When a catalog write names another room for one of them, the change is kept
//! in `room_changes` for the reminder plan to tell. It is found by comparing
//! the stored offering with the new one, so versions the device skipped, or a
//! change taken back before it synced, need no handling, and a first read, a
//! rebuilt cache or an LMS read has nothing to compare.
//!
//! Development builds also check the premise: 教務 never names a room the
//! syllabus lacks. Release builds do not compile the check, and nothing it
//! finds leaves the device.
use super::*;
use app_rules::rooms::RoomTable;
use app_rules::text::locale::{pick, ContentLanguage};
use app_rules::workspace::dates::Term;
use app_rules::workspace::records::{array, enrolled, text_or_empty as text, visible};
use serde::{Deserialize, Serialize};

/// How long a change is worth telling, e.g. once notifications are allowed.
/// Shorter than the reminder log keeps a delivered key.
pub(crate) const ROOM_CHANGE_DAYS: i64 = 2;

/// The rooms one catalog write changed for an offering.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RoomChange {
    pub(crate) offering_id: String,
    pub(crate) changed_at: DateTime<Utc>,
    /// The rooms of each changed slot before and after (`slot_rooms`).
    pub(crate) rooms: Vec<(String, String)>,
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
pub(crate) fn taken_courses(workspace: &Value) -> Result<Vec<&Value>, DataError> {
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

/// The stored offerings of the person's courses, to compare with after a
/// catalog write.
pub(crate) fn own_offerings(
    transaction: &Transaction<'_>,
) -> Result<HashMap<String, Value>, DataError> {
    let fields = BTreeSet::from(["courses", "memberships"]);
    let (workspace, _) = DataStore::view_from(transaction, Some(&fields))?;
    let ids: BTreeSet<_> = taken_courses(&workspace)?
        .into_iter()
        .map(|course| text(course, "offeringId"))
        .collect();
    let mut offerings = course_merge::offerings_by_id(transaction, ids)?;
    // Older versions stored 教務's catalog, which spells rooms its own way.
    offerings.retain(|_, offering| offering["catalogFile"].is_string());
    Ok(offerings)
}

/// Keeps what the write changed in the rooms of `before`.
pub(crate) fn record_changes(
    transaction: &Transaction<'_>,
    before: &HashMap<String, Value>,
) -> Result<(), DataError> {
    if before.is_empty() {
        return Ok(());
    }
    let after = course_merge::offerings_by_id(transaction, before.keys().map(String::as_str))?;
    let table = room_table_store::read_room_table(transaction)?;
    let now = crate::clock::now();
    for (id, old) in before {
        let rooms = after
            .get(id)
            .map(|new| changed_rooms(&table, old, new))
            .unwrap_or_default();
        if rooms.is_empty() {
            continue;
        }
        let change = RoomChange {
            offering_id: id.clone(),
            changed_at: now,
            rooms,
        };
        transaction.execute(
            "INSERT OR REPLACE INTO room_changes(offering_id, value) VALUES (?1, ?2)",
            params![id, serde_json::to_string(&change)?],
        )?;
    }
    Ok(())
}

pub(super) fn changes(connection: &Connection) -> Result<Vec<RoomChange>, DataError> {
    let mut statement = connection.prepare_cached("SELECT value FROM room_changes")?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|raw| Ok(serde_json::from_str(&raw?)?))
        .collect();
    rows
}

/// The rooms that differ between two versions of an offering, for the slots
/// both have, intensive and unscheduled ones too. A slot without a room
/// (mostly live online) has none to name on one side, so it is no room change.
fn changed_rooms(table: &RoomTable, old: &Value, new: &Value) -> Vec<(String, String)> {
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
pub(crate) fn untimed_rooms(offering: &Value) -> Vec<String> {
    array(offering, "schedule")
        .iter()
        .filter(|entry| entry["kind"] != "weekly")
        .filter_map(printed_room)
        .map(str::to_owned)
        .collect()
}

/// The room of a catalog schedule entry. The syllabus prints it in Japanese
/// only, so it reads the same in every content language.
pub(crate) fn printed_room(entry: &Value) -> Option<&str> {
    pick(entry.get("room"), ContentLanguage::Ja)
}

/// Compares the registrations with the catalog once a write touched either.
/// A registration whose offering the catalog does not list yet, or lists on
/// other days, says nothing. Two names that differ are only logged: the
/// syllabus follows a change within a day or two.
#[cfg(debug_assertions)]
pub(super) fn check(
    transaction: &Transaction<'_>,
    touched: &[course_merge::Touched],
) -> Result<(), DataError> {
    if !touched
        .iter()
        .any(|(_, table, _)| matches!(table.as_str(), "registrations" | "offerings"))
    {
        return Ok(());
    }
    let registrations = read_visible_rows(transaction, "registrations")?;
    if registrations.is_empty() {
        return Ok(());
    }
    let table = room_table_store::read_room_table(transaction)?;
    let catalog = course_merge::offerings_by_id(
        transaction,
        registrations.iter().map(|row| text(row, "offeringId")),
    )?;
    for registration in &registrations {
        let id = text(registration, "offeringId");
        let Some(offering) = catalog.get(id) else {
            continue;
        };
        for slot in array(registration, "schedule") {
            let room = text(slot, "room");
            let mut printed = array(offering, "schedule")
                .iter()
                .filter(|entry| same_slot(entry, slot))
                .map(printed_room)
                .peekable();
            if room.is_empty() || printed.peek().is_none() {
                continue;
            }
            let printed: Vec<&str> = printed.flatten().collect();
            debug_assert!(
                !printed.is_empty(),
                "the syllabus names no room for {id} where 教務 names {room}"
            );
            if !printed.iter().any(|printed| table.same(printed, room)) {
                log::info!(target: "app_core::data", "{id}: the syllabus names {printed:?}, 教務 {room}");
            }
        }
    }
    Ok(())
}

/// A weekly catalog slot on the registration slot's day with a period in
/// common.
#[cfg(debug_assertions)]
fn same_slot(entry: &Value, slot: &Value) -> bool {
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

#[cfg(test)]
#[path = "../tests/data__course_rooms.rs"]
mod tests;
