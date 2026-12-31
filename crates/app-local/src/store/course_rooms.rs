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
use super::record::{record, select, upsert};
#[cfg(debug_assertions)]
use super::versioned::listed;
use super::views::StoredSettings;
use super::*;
use app_rules::schedule::course_rooms::{changed_rooms, taken_courses, RoomChange};
#[cfg(debug_assertions)]
use app_rules::schedule::course_rooms::{printed_room, same_slot};
use app_rules::workspace::contracts::Offering;
#[cfg(debug_assertions)]
use app_rules::workspace::school_records::Registration;

record!(RoomChange in "room_changes" by "offering_id" {
    offering_id,
    changed_at: text,
    rooms: json,
});

/// The stored offerings of the person's courses, to compare with after a
/// catalog write.
pub(crate) fn own_offerings(
    transaction: &Transaction<'_>,
) -> Result<HashMap<String, Offering>, DataError> {
    let fields = BTreeSet::from(["courses", "memberships"]);
    let settings = StoredSettings::read(transaction)?;
    let (workspace, _) = DataStore::view_from(transaction, &fields, &settings)?;
    let taken = taken_courses(&workspace)?.into_iter();
    let ids: BTreeSet<_> = taken
        .filter_map(|course| course.offering_id.as_deref())
        .collect();
    let mut offerings = course_merge::offerings_by_id(transaction, ids)?;
    // Older versions stored 教務's catalog, which spells rooms its own way.
    offerings.retain(|_, offering| offering.catalog_file.is_some());
    Ok(offerings)
}

/// Keeps what the write changed in the rooms of `before`.
pub(crate) fn record_changes(
    transaction: &Transaction<'_>,
    before: &HashMap<String, Offering>,
) -> Result<(), DataError> {
    if before.is_empty() {
        return Ok(());
    }
    let after = course_merge::offerings_by_id(transaction, before.keys().map(String::as_str))?;
    let table = room_table_store::read_room_table(transaction)?;
    let now = app_infra::clock::now();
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
        upsert(transaction, &change)?;
    }
    Ok(())
}

pub(super) fn changes(connection: &Connection) -> Result<Vec<RoomChange>, DataError> {
    Ok(select(connection, "ORDER BY t.changed_at, t.offering_id", [])?)
}

/// Stores the changes an older format kept as JSON in `room_changes_json`. One
/// that cannot be read is left out: it was worth telling for two days.
pub(super) fn convert(transaction: &Transaction<'_>) -> Result<(), DataError> {
    let mut statement = transaction.prepare("SELECT value FROM room_changes_json")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        match serde_json::from_str::<RoomChange>(&row.get::<_, String>(0)?) {
            Ok(change) => upsert(transaction, &change)?,
            Err(error) => {
                log::warn!(target: "app_local::store", "A room change was left out: {error}")
            }
        }
    }
    Ok(())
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
    let registrations: Vec<Registration> = listed(transaction)?;
    if registrations.is_empty() {
        return Ok(());
    }
    let table = room_table_store::read_room_table(transaction)?;
    let catalog = course_merge::offerings_by_id(
        transaction,
        registrations.iter().map(|row| row.offering_id.as_str()),
    )?;
    for registration in &registrations {
        let id = &registration.offering_id;
        let Some(offering) = catalog.get(id) else {
            continue;
        };
        for slot in registration.schedule.iter().flatten() {
            let room = slot.room.as_deref().unwrap_or_default();
            let mut printed = offering
                .schedule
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
                log::info!(target: "app_local::store", "{id}: the syllabus names {printed:?}, 教務 {room}");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/data__course_rooms.rs"]
mod tests;
