//! Data of backup formats 6 to 10 as a document of its own, to be merged with
//! the one that syncs (`merge::document`). It is never written into that one:
//! that would record it as edits made now, over what other devices changed
//! since.
//!
//! Each field becomes an edit at the time it was last written, by the device
//! that wrote it. Its change is named by its content, so devices converting
//! the same data make the same changes, and converting it again adds none.
//!
//! Formats before 10 without a write history say only when a record was last
//! written as a whole. What such a record writes out counts as written then,
//! a field written out empty included; what it leaves out says nothing.
use crate::error::RuleError;
use crate::merge::document::{field_key, new, with_actor, Origin, Record, DELETED, SETTINGS};
use crate::merge::units::{identity, split, written_empty};
use crate::workspace::backup::{is_backup_setting, USER_BACKUP_TABLES};
use crate::workspace::checks::current_shape;
use crate::workspace::course_ids::is_formal;
use crate::workspace::fields::{Stamp, HISTORY, LEGACY_ID};
use crate::workspace::records::{array, not_deleted, text, text_or_empty};
use crate::workspace::settings::legacy_preference_rows;
use crate::workspace::versions::canonical_json;
use automerge::{transaction::CommitOptions, transaction::Transactable};
use automerge::{ActorId, AutoCommit, Change, ROOT};
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Settings every device starts with. Their first revision is the app's, not
/// the person's, so it is older than any edit.
const SEEDED: &[&str] = &["terms", "academicProfile", "classGroups"];

#[derive(Clone, Deserialize)]
struct Deletion {
    at: Stamp,
    deleted: Option<String>,
}

/// When formats 9 and 10 say each field of a record was written, cleared
/// fields included.
#[derive(Deserialize)]
struct History {
    /// The record revision this belongs to. Earlier versions raised `rev` and
    /// left the history as it was.
    #[serde(default)]
    rev: u64,
    fields: BTreeMap<String, Stamp>,
    #[serde(default)]
    deletion: Option<Deletion>,
}

fn milliseconds(at: &str) -> i64 {
    DateTime::parse_from_rfc3339(at).map_or(0, |at| at.timestamp_millis())
}

fn revision(row: &Value) -> u64 {
    row["rev"].as_u64().unwrap_or(0)
}

/// When an old record was last written.
fn edited(row: &Value) -> i64 {
    let at = ["updatedAt", "deletedAt"].map(|field| milliseconds(text_or_empty(row, field)));
    at[0].max(at[1])
}

fn history(kind: &str, row: &Value) -> History {
    let own = row
        .get(HISTORY)
        .and_then(|history| History::deserialize(history).ok())
        .filter(|history| history.rev == revision(row));
    if let Some(history) = own {
        return history;
    }
    let at = if SEEDED.contains(&kind) && revision(row) <= 1 {
        Stamp::default()
    } else {
        Stamp(edited(row), 0, text_or_empty(row, "updatedBy").to_owned())
    };
    let units = split(kind, row).into_keys().chain(written_empty(kind, row));
    History {
        rev: revision(row),
        fields: units.map(|unit| (unit, at.clone())).collect(),
        deletion: text(row, "deletedAt").map(|deleted| Deletion {
            at,
            deleted: Some(deleted.to_owned()),
        }),
    }
}

/// One field of old data, as it was last written. A backup holds the records its
/// writer could not read as these ([`UNREAD`]).
#[derive(Debug, Serialize, Deserialize)]
pub struct OldEdit {
    pub table: String,
    pub id: String,
    pub unit: String,
    pub value: Value,
    pub at: Stamp,
}

/// The edits of one old record: `kind` is its table, or a setting's key.
pub fn edits(kind: &str, table: &str, id: &str, row: &Value) -> Vec<OldEdit> {
    let history = history(kind, row);
    let mut units = split(kind, row);
    let edit = |unit: String, value: Value, at: Stamp| OldEdit {
        table: table.to_owned(),
        id: id.to_owned(),
        unit,
        value,
        at,
    };
    let mut found = Vec::new();
    for (unit, at) in history.fields {
        let value = units.remove(&unit).unwrap_or(Value::Null);
        found.push(edit(unit, value, at));
    }
    // A field no history names is older than any edit.
    for (unit, value) in units {
        found.push(edit(unit, value, Stamp::default()));
    }
    let deletion = history.deletion;
    found.extend(deletion.map(|of| edit(DELETED.to_owned(), json!(of.deleted), of.at)));
    found
}

/// Where a backup keeps the records its writer could not read, field by field as
/// the document has them: one a newer version wrote has no row to export, and
/// its table may be unknown.
pub const UNREAD: &str = "unread";

/// The fields of a record as a backup keeps them under [`UNREAD`].
pub fn unread<'a>(
    table: &'a str,
    id: &'a str,
    record: &'a Record,
) -> impl Iterator<Item = OldEdit> + 'a {
    record.0.iter().map(move |(unit, edit)| OldEdit {
        table: table.to_owned(),
        id: id.to_owned(),
        unit: unit.clone(),
        value: edit.value.clone(),
        at: edit.at.clone(),
    })
}

/// `edits` as changes, one for what was written to a record at one time.
/// Which actor made a change is its content's hash: the same edits are the
/// same change wherever they are converted.
pub fn changes(edits: Vec<OldEdit>) -> Result<Vec<Change>, RuleError> {
    let mut written: BTreeMap<_, BTreeMap<String, Value>> = BTreeMap::new();
    for edit in edits {
        let key = field_key(&edit.table, &edit.id, &edit.unit);
        let change = written.entry((edit.table, edit.id, edit.at));
        change.or_default().insert(key, edit.value);
    }
    let mut changes = Vec::new();
    for ((_, _, Stamp(ms, _, by)), fields) in written {
        let content = canonical_json(&json!([ms, by, fields]))?;
        let actor = ActorId::from(&Sha256::digest(content.as_bytes())[..16]);
        let mut doc = with_actor(actor)?;
        for (key, value) in fields {
            doc.put(ROOT, key, canonical_json(&value)?)?;
        }
        let message = Origin::Converted.message(&by);
        doc.commit_with(CommitOptions::default().with_time(ms).with_message(message));
        changes.extend(doc.get_changes(&[]));
    }
    Ok(changes)
}

/// The rows of an old copy that say something: of rows about one target, a
/// deleted one is left out when the one that showed was not. Devices made
/// such rows apart, and a merge of the formats before took the superseded
/// ones away as deletions, which must not reach what superseded them.
fn telling<'a>(table: &str, rows: &'a [Value]) -> Vec<(String, &'a Value)> {
    let mut found: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for row in rows {
        // The person's copy of a school course left its old id to its formal
        // one the same way.
        let formal = |other: &&Value| {
            text(other, "id").is_some_and(is_formal)
                && text(other, "offeringId").is_some()
                && other["offeringId"] == row["offeringId"]
                && year(other) == year(row)
        };
        let moved = table == "manual_courses"
            && !not_deleted(row)
            && !text(row, "id").is_some_and(is_formal)
            && rows.iter().any(|other| formal(&other));
        if let Some(id) = identity(table, row).filter(|_| !moved) {
            found.entry(id).or_default().push(row);
        }
    }
    let mut telling = Vec::new();
    for (id, rows) in found {
        let shown = rows
            .iter()
            .max_by_key(|row| (revision(row), edited(row), text_or_empty(row, "updatedBy")));
        let live = shown.is_some_and(|row| not_deleted(row));
        let rows = rows.into_iter().filter(|row| !live || not_deleted(row));
        telling.extend(rows.map(|row| (id.clone(), row)));
    }
    telling
}

fn year(row: &Value) -> Option<&str> {
    text(row, "termId")?.get(..4)
}

/// `row` with the id it had, when old class-session changes on it may still be
/// converted.
fn with_legacy_id(table: &str, id: &str, row: &Value) -> Value {
    let mut row = row.clone();
    let sessions = match table {
        "schedule_overrides" => row["targetKind"] != "exam",
        "course_overrides" => !array(&row, "extraClasses").is_empty(),
        _ => false,
    };
    // An id made from what the row is about is this version's.
    let own = text(&row, "id").is_some_and(|own| own != id && !own.starts_with(table));
    if sessions && own && row[LEGACY_ID].is_null() {
        let at = history(table, &row).fields.into_values().max();
        row[LEGACY_ID] = row["id"].clone();
        if row[HISTORY]["fields"].is_object() {
            row[HISTORY]["fields"][LEGACY_ID] = json!(at.unwrap_or_default());
        }
    }
    row
}

/// The synced settings of a copy by key, those of the releases that kept every
/// preference in one row included.
pub(crate) fn setting_rows(copy: &Value) -> impl Iterator<Item = (String, Value)> + '_ {
    array(&copy["tables"], SETTINGS).iter().flat_map(|row| {
        let own = text(row, "key").filter(|key| is_backup_setting(key));
        let own = own.map(|key| (key.to_owned(), row.clone()));
        let bundled = legacy_preference_rows(row)
            .filter_map(|row| Some((text(&row, "key")?.to_owned(), row)));
        own.into_iter().chain(bundled)
    })
}

/// A backup, or a cloud copy of format 6 to 10, as a document of its own.
pub fn convert(copy: &Value) -> Result<AutoCommit, RuleError> {
    let rows = |table: &str| array(&copy["tables"], table);
    let mut found = Vec::new();
    for table in USER_BACKUP_TABLES {
        for (id, row) in telling(table, rows(table)) {
            let row = with_legacy_id(table, &id, row);
            found.extend(edits(table, table, &id, &current_shape(table, row)));
        }
    }
    for (key, row) in setting_rows(copy) {
        found.extend(edits(&key, SETTINGS, &key, &row));
    }
    if let Some(unread) = copy.get(UNREAD) {
        found.extend(Vec::<OldEdit>::deserialize(unread)?);
    }
    let mut doc = new()?;
    doc.apply_changes(changes(found)?)?;
    Ok(doc)
}

#[cfg(test)]
#[path = "../tests/merge__old_copy.rs"]
mod tests;
