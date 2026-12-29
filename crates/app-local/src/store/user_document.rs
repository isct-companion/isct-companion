//! The person's document (`app_rules::merge::document`) in the store, and the
//! user tables generated from it. A write of a record or a synced setting goes
//! to the document first; nothing else writes those rows
//! (`approach/cloud-record-merge`).
//!
//! The document names courses by external key and the rows by this device's
//! ids (`course_keys`), so what a course id means can change without an edit.
//! That only marks the tables stale, and they are generated again before the
//! transaction commits or next writes a record.
use super::*;
use app_rules::merge::document::{self, field_key, Origin, Record, DELETED, SETTINGS};
use app_rules::merge::drafts::{is_description, offering_key};
use app_rules::merge::old_copy::{self, OldEdit};
use app_rules::merge::units::{identity, split, Units};
use app_rules::workspace::backup::{is_backup_setting, USER_BACKUP_TABLES};
use app_rules::workspace::fields::HISTORY;
use automerge::AutoCommit;
use std::collections::BTreeMap;

/// A record of the document as this device stores it.
pub(super) struct Held {
    /// The row, without a revision.
    pub row: Value,
    pub record: Record,
    /// Whether this version can read it. One it cannot stays in the document
    /// and changes no row.
    pub readable: bool,
    /// The ids the document has it under: one course can be known by several
    /// keys until devices agree on one.
    names: Vec<String>,
}

pub(crate) fn load(connection: &Connection) -> Result<AutoCommit, DataError> {
    let bytes: Vec<u8> =
        connection.query_row("SELECT data FROM user_document", [], |row| row.get(0))?;
    Ok(document::load(&bytes)?)
}

fn store(transaction: &Transaction<'_>, doc: &mut AutoCommit) -> Result<(), DataError> {
    transaction.execute("UPDATE user_document SET data=?1", [doc.save()])?;
    Ok(())
}

/// Course ids moved: the rows that name courses must be generated again.
pub(super) fn mark_stale(transaction: &Transaction<'_>) -> Result<(), DataError> {
    transaction.execute("UPDATE user_document SET stale=1 WHERE stale=0", [])?;
    Ok(())
}

fn is_stale(connection: &Connection) -> Result<bool, DataError> {
    let stale: Option<bool> = connection
        .query_row("SELECT stale FROM user_document", [], |row| row.get(0))
        .optional()?;
    Ok(stale.unwrap_or(false))
}

/// Generates the tables again when course ids moved since.
pub(super) fn refresh(transaction: &Transaction<'_>) -> Result<(), DataError> {
    if is_stale(transaction)? {
        generate(transaction, &mut load(transaction)?)?;
    }
    Ok(())
}

/// Gives a store without a document one: a new store's of its defaults, an
/// older store's of its rows, as any older copy is converted.
pub(super) fn ensure(transaction: &Transaction<'_>) -> Result<(), DataError> {
    let held = transaction
        .query_row("SELECT EXISTS(SELECT 1 FROM user_document)", [], |row| row.get::<_, bool>(0))?;
    if held {
        return Ok(());
    }
    let mut tables = Map::new();
    for table in USER_BACKUP_TABLES {
        let mut rows = read_rows(transaction, table)?;
        for row in &mut rows {
            course_keys::to_synced(transaction, table, row)?;
        }
        tables.insert((*table).into(), rows.into());
    }
    let mut settings = read_settings_export(transaction)?;
    for row in &mut settings {
        let kept: Option<String> = transaction
            .query_row(
                "SELECT value FROM settings WHERE key='history:' || ?1",
                [string_field(row, "key")?],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(history) = kept {
            row[HISTORY] = serde_json::from_str(&history).unwrap_or(Value::Null);
        }
    }
    tables.insert(SETTINGS.into(), settings.into());
    let mut doc = old_copy::convert(&json!({"tables": tables}))?;
    transaction.execute("INSERT INTO user_document (id, data) VALUES (1, ?1)", [doc.save()])?;
    transaction.execute("DELETE FROM settings WHERE key LIKE 'history:%'", [])?;
    generate(transaction, &mut doc)
}

/// The records of `table` in `doc`, by their row's id.
pub(super) fn rows_of(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
    table: &str,
) -> Result<BTreeMap<String, Held>, DataError> {
    let records = document::records(doc, table)?;
    let was_stale = is_stale(transaction)?;
    loop {
        transaction.execute("UPDATE user_document SET stale=0 WHERE stale=1", [])?;
        let mut found = BTreeMap::<String, Held>::new();
        for (name, record) in &records {
            let row = internal_row(transaction, table, name, record)?;
            let id = match offering_key(&row) {
                Some(key) if table == "manual_courses" && !is_description(&row) => {
                    course_keys::lookup(transaction, &key)?
                }
                _ => identity(table, &row),
            };
            let Some(id) = id else { continue };
            match found.get_mut(&id) {
                Some(held) => {
                    held.record.join(table, record.clone());
                    held.names.push(name.clone());
                    held.row = internal_row(transaction, table, name, &held.record)?;
                }
                None => {
                    let held = Held {
                        readable: false,
                        row,
                        record: record.clone(),
                        names: vec![name.clone()],
                    };
                    found.insert(id, held);
                }
            }
        }
        // Naming a course can find that two ids are one: read them again.
        if is_stale(transaction)? {
            continue;
        }
        if was_stale {
            mark_stale(transaction)?;
        }
        for (id, held) in &mut found {
            held.row["id"] = id.as_str().into();
            held.readable = readable(table, &held.row);
            if !held.readable {
                log::warn!(target: "app_local::store", "A record of {table} cannot be read");
            }
        }
        return Ok(found);
    }
}

fn readable(table: &str, row: &Value) -> bool {
    validate_user_record(table, row).is_ok()
        && (table != "session_records"
            || row["deletedAt"].is_string()
            || app_rules::schedule::session_diff::check_record(row).is_ok())
}

fn internal_row(
    transaction: &Transaction<'_>,
    table: &str,
    name: &str,
    record: &Record,
) -> Result<Value, DataError> {
    let mut row = record.row(table);
    row.insert("id".into(), name.into());
    row.insert("rev".into(), 0.into());
    let mut row = Value::Object(row);
    course_keys::from_synced(transaction, table, &mut row)?;
    Ok(row)
}

/// Generates every table and synced setting, courses first: other records'
/// course references are read by them.
pub(super) fn generate(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
) -> Result<(), DataError> {
    loop {
        transaction.execute("UPDATE user_document SET stale=0 WHERE stale=1", [])?;
        for table in USER_BACKUP_TABLES {
            generate_table(transaction, doc, table)?;
        }
        if !is_stale(transaction)? {
            break;
        }
    }
    generate_settings(transaction, doc)
}

pub(super) fn generate_table(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
    table: &str,
) -> Result<(), DataError> {
    let held = rows_of(transaction, doc, table)?;
    let mut stored = BTreeMap::new();
    for row in read_rows(transaction, table)? {
        let id = string_field(&row, "id")?.to_owned();
        if held.contains_key(&id) {
            stored.insert(id, row);
        } else {
            transaction.execute(&format!("DELETE FROM {table} WHERE id=?1"), [id])?;
        }
    }
    for (id, Held { mut row, .. }) in held.into_iter().filter(|(_, held)| held.readable) {
        // A row's revision counts its changes here: forms check it.
        let rev = stored
            .get(&id)
            .map_or(0, |row| row["rev"].as_u64().unwrap_or(0));
        row["rev"] = rev.into();
        if stored.get(&id) != Some(&row) {
            row["rev"] = (rev + 1).into();
            upsert_row(transaction, table, &row, true)?;
        }
    }
    Ok(())
}

fn generate_settings(transaction: &Transaction<'_>, doc: &mut AutoCommit) -> Result<(), DataError> {
    let records = document::records(doc, SETTINGS)?;
    let mut stored: BTreeMap<String, Value> = BTreeMap::new();
    for row in read_settings_export(transaction)? {
        let key = string_field(&row, "key")?;
        if is_backup_setting(key) {
            stored.insert(key.to_owned(), row);
        }
    }
    for (key, record) in records {
        if !is_backup_setting(&key) {
            continue;
        }
        let mut row = record.row(&key);
        let value = row.remove("value").unwrap_or(Value::Null);
        let current = stored.remove(&key);
        if validate_setting(&key, &value).is_err() {
            log::warn!(target: "app_local::store", "The setting {key} cannot be read");
            continue;
        }
        let same = current.as_ref().is_some_and(|held| {
            held["value"] == value
                && held["updatedAt"] == row["updatedAt"]
                && held["updatedBy"] == row["updatedBy"]
                && held["deletedAt"].is_null()
        });
        if !same {
            let rev = current.map_or(0, |held| held["rev"].as_u64().unwrap_or(0)) + 1;
            write_setting(
                transaction,
                &json!({"key": key, "value": value, "source": "user", "rev": rev,
                    "updatedAt": row["updatedAt"], "updatedBy": row["updatedBy"]}),
            )?;
        }
    }
    for key in stored.keys() {
        transaction.execute("DELETE FROM settings WHERE key=?1", [key])?;
    }
    Ok(())
}

/// The name the document has the record of the row `id` by, or the one every
/// device would give it.
pub(super) fn record_name(
    transaction: &Transaction<'_>,
    table: &str,
    id: &str,
    held: Option<&Held>,
    row: &Value,
) -> Result<String, DataError> {
    let mut row = synced(transaction, table, row)?;
    row["id"] = id.into();
    let name = identity(table, &row).unwrap_or_else(|| id.to_owned());
    let known = held.map_or(&[][..], |held| &held.names);
    Ok(match known.first() {
        Some(first) if !known.contains(&name) => first.clone(),
        _ => name,
    })
}

pub(super) fn synced(
    connection: &Connection,
    table: &str,
    row: &Value,
) -> Result<Value, DataError> {
    let mut row = row.clone();
    course_keys::to_synced(connection, table, &mut row)?;
    Ok(row)
}

/// The fields of `row` as the document has them.
pub(super) fn units(connection: &Connection, table: &str, row: &Value) -> Result<Units, DataError> {
    Ok(split(table, &synced(connection, table, row)?))
}

/// What the document's edit that turns the row `previous` into one of the
/// fields `next`, with the id `id`, writes. `rewritten` fields count as
/// written though their value stays.
pub(super) fn edits(
    transaction: &Transaction<'_>,
    table: &str,
    held: Option<&Held>,
    previous: Option<&Value>,
    (row, next): (&Value, Units),
    rewritten: &BTreeSet<String>,
) -> Result<Vec<(String, Value)>, DataError> {
    let old = previous.map(|row| units(transaction, table, row));
    let mut changes = local_edit::changes(&old.transpose()?.unwrap_or_default(), next, rewritten);
    if previous.is_some_and(|row| row["deletedAt"].is_string()) {
        changes.insert(DELETED.into(), Value::Null);
    }
    let name = record_name(transaction, table, string_field(row, "id")?, held, row)?;
    Ok(changes
        .into_iter()
        .map(|(unit, value)| (field_key(table, &name, &unit), value))
        .collect())
}

/// The fields of the setting `key` as the document has them.
pub(super) fn setting_units(key: &str, value: &Value) -> Units {
    split(key, &json!({"key": key, "value": value}))
}

/// What the document's edit of the setting `key` into `next` writes.
pub(super) fn setting_edits(
    key: &str,
    previous: Option<&Value>,
    next: Units,
) -> Vec<(String, Value)> {
    let old = previous.map(|row| split(key, row)).unwrap_or_default();
    local_edit::changes(&old, next, &BTreeSet::new())
        .into_iter()
        .map(|(unit, value)| (field_key(SETTINGS, key, &unit), value))
        .collect()
}

/// Commits one edit of the person's to the document and generates `table`
/// from it, or the settings.
pub(super) fn write(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
    table: &str,
    edits: Vec<(String, Value)>,
    device: &str,
) -> Result<(), DataError> {
    if edits.is_empty() {
        return Ok(());
    }
    document::write(doc, edits, app_infra::clock::now(), device, Origin::Edit)?;
    store(transaction, doc)?;
    if table == SETTINGS {
        generate_settings(transaction, doc)
    } else {
        generate_table(transaction, doc, table)
    }
}

/// Commits one edit of any records and generates everything from it.
pub(super) fn commit(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
    edits: Vec<(String, Value)>,
    (device, origin): (&str, Origin),
) -> Result<(), DataError> {
    if !edits.is_empty() {
        document::write(doc, edits, app_infra::clock::now(), device, origin)?;
        store(transaction, doc)?;
    }
    generate(transaction, doc)
}

/// The document's edit that deletes the record whose row is `row`.
pub(super) fn deletion(
    transaction: &Transaction<'_>,
    table: &str,
    id: &str,
    held: Option<&Held>,
    row: &Value,
) -> Result<(String, Value), DataError> {
    let name = record_name(transaction, table, id, held, row)?;
    Ok((field_key(table, &name, DELETED), now().into()))
}

/// Merges edits made earlier, each group with the row it is of, as a document
/// of their own (`merge::old_copy`). One the document shows already, at that
/// time or later, adds nothing.
///
/// A restore on the device `restored` deletes the records its copy lacks and
/// brings back the old rows they were made from. What those rows say is then
/// what the person restored: it is written as an edit made now, or the
/// deletion and what was converted before would stay the later.
pub(super) fn adopt(
    transaction: &Transaction<'_>,
    edits: Vec<(Value, Vec<OldEdit>)>,
    restored: Option<&str>,
) -> Result<(), DataError> {
    refresh(transaction)?;
    let mut doc = load(transaction)?;
    let mut tables = BTreeMap::new();
    let mut found = Vec::new();
    let mut now = BTreeMap::new();
    for (row, edits) in edits {
        let id = string_field(&row, "id")?;
        for mut edit in edits {
            let held = match tables.entry(edit.table.clone()) {
                std::collections::btree_map::Entry::Occupied(held) => held.into_mut(),
                std::collections::btree_map::Entry::Vacant(place) => {
                    place.insert(rows_of(transaction, &mut doc, &edit.table)?)
                }
            }
            .get(id);
            if let Some(held) = held.filter(|_| restored.is_some()) {
                let name = record_name(transaction, &edit.table, id, Some(held), &row)?;
                let key = |unit: &str| field_key(&edit.table, &name, unit);
                if held.record.deleted_at().is_some() {
                    for unit in held.record.0.keys() {
                        now.entry(key(unit)).or_insert(Value::Null);
                    }
                }
                now.insert(key(&edit.unit), edit.value);
                continue;
            }
            let shown = held.and_then(|held| held.record.0.get(&edit.unit));
            if shown.is_some_and(|shown| shown.at >= edit.at) {
                continue;
            }
            edit.id = record_name(transaction, &edit.table, id, held, &row)?;
            found.push(edit);
        }
    }
    let mut earlier = document::new()?;
    earlier
        .apply_changes(old_copy::changes(found)?)
        .map_err(app_rules::error::RuleError::from)?;
    merge(transaction, &mut doc, &mut earlier)?;
    if let Some(device) = restored {
        commit(transaction, &mut doc, now.into_iter().collect(), (device, Origin::Edit))?;
    }
    Ok(())
}

/// Merges another document into the store's.
pub(crate) fn merge(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
    other: &mut AutoCommit,
) -> Result<(), DataError> {
    let before = document::version(doc);
    doc.merge(other)
        .map_err(app_rules::error::RuleError::from)?;
    if document::version(doc) == before {
        return Ok(());
    }
    store(transaction, doc)?;
    generate(transaction, doc)
}
