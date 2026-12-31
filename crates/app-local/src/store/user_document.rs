//! The person's document (`app_rules::merge::document`) in the store, and the
//! user tables generated from it. A write of a record or a synced setting goes
//! to the document first; nothing else writes those rows
//! (`approach/cloud-record-merge`).
//!
//! The document names courses by external key and the rows by this device's
//! ids (`course_keys`), so what a course id means can change without an edit.
//! That only marks the tables stale, and they are generated again before the
//! transaction commits or next writes a record.
use super::record::upsert;
use super::record_json::from_row;
use super::user_tables::{UserRecord, USER_TABLES};
use super::*;
use app_rules::merge::document::{self, field_key, Origin, Record, DELETED, SETTINGS};
use app_rules::merge::drafts::{is_description, offering_key};
use app_rules::merge::old_copy::{self, OldEdit};
use app_rules::merge::units::{identity, split, Units};
use app_rules::workspace::backup::is_backup_setting;
use app_rules::workspace::contracts::SyncMeta;
use app_rules::workspace::fields::HISTORY;
use automerge::{AutoCommit, ChangeHash};
use std::collections::BTreeMap;

/// A record of the document as this device stores it.
pub(super) struct Held {
    /// The row, without a revision.
    pub row: Value,
    pub record: Record,
    /// Whether this version can read it. One it cannot stays in the document
    /// and has no row.
    pub readable: bool,
    /// The ids the document has it under: one course can be known by several
    /// keys until devices agree on one.
    names: Vec<String>,
}

mod storage;
pub(super) use storage::Cache;
pub(crate) use storage::{info, load};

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

/// Gives a new store a document, of its defaults, and generates the tables an
/// upgrade left to it.
pub(super) fn ensure(transaction: &Transaction<'_>) -> Result<(), DataError> {
    if !exists(transaction)? {
        convert(transaction, &[])?;
    }
    storage::initialize(transaction)?;
    refresh(transaction)
}

/// Makes the document of an older store's rows, which still are JSON in
/// `value` of `json_tables`. A store without a device id never got its
/// defaults, so it holds nothing of the person's: it is given a document as a
/// new one is.
pub(super) fn convert_older(
    transaction: &Transaction<'_>,
    json_tables: &[&str],
) -> Result<(), DataError> {
    if exists(transaction)? || read_setting(transaction, "deviceId")?.is_none() {
        return Ok(());
    }
    convert(transaction, json_tables)
}

fn exists(transaction: &Transaction<'_>) -> Result<bool, DataError> {
    Ok(
        transaction
            .query_row("SELECT EXISTS(SELECT 1 FROM user_document)", [], |row| row.get(0))?,
    )
}

/// Stores a document of the synced settings and the JSON rows of `tables`, as
/// any older copy is converted. The tables are stale until generated from it.
fn convert(transaction: &Transaction<'_>, json_tables: &[&str]) -> Result<(), DataError> {
    transaction.execute("DELETE FROM user_changes", [])?;
    let courses = if json_tables.contains(&"manual_courses") {
        json_rows(transaction, "manual_courses")?
    } else {
        Vec::new()
    };
    let mut tables = Map::new();
    for table in json_tables {
        let mut rows = json_rows(transaction, table)?;
        for row in &mut rows {
            course_keys::to_synced_among(transaction, &courses, table, row)?;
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
    transaction
        .execute("INSERT INTO user_document (id, data, stale) VALUES (1, ?1, 1)", [doc.save()])?;
    transaction.execute("DELETE FROM settings WHERE key LIKE 'history:%'", [])?;
    Ok(())
}

/// The rows of a table an older format kept as JSON in `value`.
fn json_rows(transaction: &Transaction<'_>, table: &str) -> Result<Vec<Value>, DataError> {
    let mut statement = transaction.prepare(&format!("SELECT value FROM {table} ORDER BY id"))?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|raw| {
            serde_json::from_str(&raw?)
                .map_err(|_| DataError::storage(format!("{table} contains invalid JSON")))
        })
        .collect();
    rows
}

/// The records of `table` in `doc`, by their row's id.
pub(super) fn rows_of(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
    table: &str,
) -> Result<BTreeMap<String, Held>, DataError> {
    let records = document::records_at(doc, table, app_infra::clock::now())?;
    let was_stale = is_stale(transaction)?;
    let mut stale = was_stale;
    loop {
        // A backup reads an already settled snapshot on a read-only connection.
        if stale {
            transaction.execute("UPDATE user_document SET stale=0 WHERE stale=1", [])?;
        }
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
                    held.record
                        .resolve_deletion(doc.document(), table, &held.names)?;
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
        stale = is_stale(transaction)?;
        if stale {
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
    let known = USER_TABLES.iter().find(|known| known.name == table);
    known.is_some_and(|known| (known.reads)(row))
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
fn generate(transaction: &Transaction<'_>, doc: &mut AutoCommit) -> Result<(), DataError> {
    loop {
        transaction.execute("UPDATE user_document SET stale=0 WHERE stale=1", [])?;
        for table in USER_TABLES {
            (table.generate)(transaction, doc)?;
        }
        if !is_stale(transaction)? {
            break;
        }
    }
    generate_settings(transaction, doc)
}

pub(super) fn generate_table<R: UserRecord>(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
) -> Result<(), DataError> {
    let table = R::TABLE;
    let held = rows_of(transaction, doc, table)?;
    let direct = held
        .iter()
        .all(|(id, row)| row.names.len() == 1 && row.names[0] == *id);
    if direct {
        transaction
            .execute("INSERT OR IGNORE INTO user_direct_tables(name) VALUES (?1)", [table])?;
    } else {
        transaction.execute("DELETE FROM user_direct_tables WHERE name=?1", [table])?;
    }
    let mut stored = BTreeMap::new();
    for record in user_tables::all::<R>(transaction)? {
        let id = record.meta().id.clone();
        if held.get(&id).is_some_and(|held| held.readable) {
            stored.insert(id, record);
        } else {
            // Even the field that gives the row its id may be unreadable.
            transaction.execute(
                "INSERT INTO user_hidden_revisions (table_name, id, rev) VALUES (?1, ?2, ?3)",
                params![table, id, record.meta().rev],
            )?;
            transaction.execute(&format!("DELETE FROM {table} WHERE id=?1"), [id])?;
        }
    }
    for (id, held) in held.into_iter().filter(|(_, held)| held.readable) {
        project(transaction, held.row, stored.get(&id))?;
    }
    Ok(())
}

/// Stores the row of a record as the document has it, with a new revision when it
/// says something else than `stored`.
fn project<R: UserRecord>(
    tx: &Transaction<'_>,
    row: Value,
    stored: Option<&R>,
) -> Result<(), DataError> {
    let mut record: R = from_row(&row)?;
    // A form may still hold the last visible revision when a row returns.
    // Consume it in the same transaction as the new projection.
    let rev = match stored {
        Some(before) => before.meta().rev,
        None => tx
            .prepare_cached(
                "DELETE FROM user_hidden_revisions WHERE table_name=?1 AND id=?2 RETURNING rev",
            )?
            .query_row([R::TABLE, &record.meta().id], |r| r.get::<_, u64>(0))
            .optional()?
            .unwrap_or(0),
    };
    record.meta_mut().rev = rev;
    if stored != Some(&record) {
        record.meta_mut().rev = rev + 1;
        upsert(tx, &record)?;
    }
    Ok(())
}

/// Only tables whose document names match their local ids allow a point lookup.
fn direct(tx: &Transaction<'_>, table: &str) -> Result<bool, DataError> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM user_direct_tables WHERE name=?1)",
        [table],
        |row| row.get(0),
    )?)
}

pub(super) fn held_for_edit(
    tx: &Transaction<'_>,
    doc: &mut AutoCommit,
    table: &str,
    renamed: bool,
) -> Result<BTreeMap<String, Held>, DataError> {
    if !renamed && table != "manual_courses" && direct(tx, table)? {
        return Ok(BTreeMap::new());
    }
    rows_of(tx, doc, table)
}

/// The record of `meta` as the document has it. The projection omits fields from
/// newer versions, even inside a room or lesson. Compare the complete row on both
/// sides of a local edit so those fields keep their values and their original
/// timestamps.
pub(super) fn whole_row(
    tx: &Transaction<'_>,
    doc: &mut AutoCommit,
    table: &str,
    held: &BTreeMap<String, Held>,
    meta: &SyncMeta,
) -> Result<Value, DataError> {
    let id = meta.id.as_str();
    let mut row = match held.get(id) {
        Some(before) => before.row.clone(),
        None => {
            let record = document::select(doc, table, Some(id), app_infra::clock::now())?
                .remove(id)
                .ok_or_else(|| DataError::storage(format!("missing document record in {table}")))?;
            internal_row(tx, table, id, &record)?
        }
    };
    row["rev"] = meta.rev.into();
    Ok(row)
}

/// Fails when the document holds the record `id` though it has no row: this
/// version cannot read it, and an edit would write over what it says.
/// `held` is what [`held_for_edit`] gave.
pub(super) fn check_unread(
    doc: &mut AutoCommit,
    table: &str,
    id: &str,
    held: &BTreeMap<String, Held>,
) -> Result<(), DataError> {
    let unread = match held.get(id) {
        Some(held) => !held.readable,
        // A direct lookup skips the table scan. A scan can also miss a record
        // whose identity field (for example its date) is itself unreadable.
        None => document::select(doc, table, Some(id), app_infra::clock::now())?.contains_key(id),
    };
    if unread {
        let message = format!("a newer version wrote this record of {table}");
        return Err(DataError::Compatibility(message));
    }
    Ok(())
}

pub(super) fn generate_record<R: UserRecord>(
    tx: &Transaction<'_>,
    doc: &mut AutoCommit,
    id: &str,
) -> Result<(), DataError> {
    let mut found = document::select(doc, R::TABLE, Some(id), app_infra::clock::now())?;
    if let Some(record) = found.remove(id) {
        let row = internal_row(tx, R::TABLE, id, &record)?;
        let named = identity(R::TABLE, &row).as_deref() == Some(id);
        if named && !is_stale(tx)? && readable(R::TABLE, &row) {
            let stored: Option<R> = user_tables::find(tx, id)?;
            return project(tx, row, stored.as_ref());
        }
    }
    generate_table::<R>(tx, doc)
}

fn generate_settings(transaction: &Transaction<'_>, doc: &mut AutoCommit) -> Result<(), DataError> {
    let records = document::records_at(doc, SETTINGS, app_infra::clock::now())?;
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
    let id = string_field(row, "id")?;
    // A direct row keeps its original name even if it has since gained an external key.
    let name = if previous.is_some() && held.is_none() {
        id.to_owned()
    } else {
        record_name(transaction, table, id, held, row)?
    };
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

/// Commits one edit of the person's.
pub(super) fn write(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
    edits: Vec<(String, Value)>,
    (device, origin): (&str, Origin),
) -> Result<(), DataError> {
    if edits.is_empty() {
        return Ok(());
    }
    let before = doc.get_heads();
    let target = edits.first().and_then(|(key, _)| document::parse_key(key));
    if let Some((table, id, _)) = target {
        let prefix = field_key(table, &id, "");
        let known = USER_TABLES.iter().find(|known| known.name == table);
        if let Some(known) = known.filter(|_| table != "manual_courses") {
            if direct(transaction, table)? && edits.iter().all(|(key, _)| key.starts_with(&prefix))
            {
                document::write(doc, edits, app_infra::clock::now(), device, origin)?;
                storage::persist(transaction, doc, &before)?;
                return (known.generate_record)(transaction, doc, &id);
            }
        }
    }
    document::write(doc, edits, app_infra::clock::now(), device, origin)?;
    save(transaction, doc, &before)
}

/// Stores the document and generates what it got since `before` again.
fn save(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
    before: &[ChangeHash],
) -> Result<(), DataError> {
    let edited = document::tables_since(doc, before);
    if doc.get_heads() == before {
        return Ok(());
    }
    storage::persist(transaction, doc, before)?;
    // References to a course are read by its row.
    if edited.contains("manual_courses") {
        return generate(transaction, doc);
    }
    for table in USER_TABLES {
        if edited.contains(table.name) {
            (table.generate)(transaction, doc)?;
        }
    }
    if edited.contains(SETTINGS) {
        generate_settings(transaction, doc)?;
    }
    Ok(())
}

/// The document's edit that deletes the record whose row is `row`.
pub(super) fn deletion(
    transaction: &Transaction<'_>,
    table: &str,
    id: &str,
    held: Option<&Held>,
    row: &Value,
) -> Result<(String, Value), DataError> {
    let name = if held.is_none() {
        id.to_owned()
    } else {
        record_name(transaction, table, id, held, row)?
    };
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
        write(transaction, &mut doc, now.into_iter().collect(), (device, Origin::Edit))?;
    }
    Ok(())
}

/// Merges another document into the store's.
pub(crate) fn merge(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
    other: &mut AutoCommit,
) -> Result<(), DataError> {
    let before = doc.get_heads();
    doc.merge(other)
        .map_err(app_rules::error::RuleError::from)?;
    save(transaction, doc, &before)
}
