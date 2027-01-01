use super::*;
use app_rules::merge::document::{self, field_key, Origin, Record, DELETED, SETTINGS};
use app_rules::merge::old_copy::{self, UNREAD};
use app_rules::merge::units::Units;
use app_rules::workspace::backup::{backup_document, is_backup_setting, USER_BACKUP_TABLES};
use app_rules::workspace::fields::HISTORY;
use app_rules::workspace::records::not_deleted;
use app_rules::workspace::settings::{synced_preference, SYNCED_PREFERENCES};
use automerge::AutoCommit;
use std::collections::BTreeMap;
use user_document::{Held, TableRows};

impl DataStore {
    /// The person's records and synced settings as a readable backup file
    /// holds them, from one SQLite snapshot, each with when its fields were
    /// written. A record this version cannot read goes in field by field
    /// ([`UNREAD`]), since a restore deletes what its copy lacks.
    pub fn export_document(&self) -> Result<Value, DataError> {
        let mut database = self.open()?;
        let transaction = database.transaction()?;
        let mut doc = user_document::load(&transaction)?;
        let mut tables = Map::new();
        let mut unread = Vec::new();
        let mut save_unread = |table: &str, records: BTreeMap<String, Record>| {
            for (name, record) in records {
                unread.extend(old_copy::unread(table, &name, &record));
            }
        };
        for table in USER_BACKUP_TABLES {
            let TableRows { rows, records } = backup_rows(&transaction, &mut doc, table)?;
            tables.insert((*table).into(), synced_rows(&transaction, table, rows)?.into());
            save_unread(table, records);
        }
        for table in extra_tables(&doc)? {
            save_unread(&table, document::records_at(&mut doc, &table, app_infra::clock::now())?);
        }

        // SQLite may still show the last readable value. Keep every setting
        // without a matching projection in the backup as document fields.
        let mut records = document::records_at(&mut doc, SETTINGS, app_infra::clock::now())?;
        let mut settings = read_settings_export(&transaction)?;
        settings.retain_mut(|row| {
            let Some(key) = row["key"].as_str() else {
                return false;
            };
            let Some(record) = records.get(key) else {
                return false;
            };
            if !is_backup_setting(key) || row["value"] != setting_value(key, record) {
                return false;
            }
            let history = record.history(row["rev"].as_u64().unwrap_or(0));
            records.remove(key);
            row[HISTORY] = history;
            true
        });
        save_unread(SETTINGS, records);
        tables.insert(SETTINGS.into(), settings.into());
        let mut backup = backup_document(Value::String(now()), Value::Object(tables));
        backup[UNREAD] = serde_json::to_value(unread)?;
        Ok(backup)
    }

    /// The committed heads digest and latest device timestamp, without opening Automerge.
    pub fn document_info(&self) -> Result<(String, i64), DataError> {
        user_document::info(&*self.open()?)
    }

    /// The person's document, with everything committed so far.
    pub fn user_document(&self) -> Result<AutoCommit, DataError> {
        let mut reader = self.open()?;
        let tx = reader.transaction()?;
        user_document::load(&tx)
    }

    /// Merges another copy's document under an IMMEDIATE transaction,
    /// including edits committed during the network round trip. This device's
    /// own settings and identity are in no document.
    pub fn merge_document(
        &self,
        other: &mut AutoCommit,
        source: WorkspaceChangeSource,
    ) -> Result<(), DataError> {
        self.write(Some(source), |transaction| {
            let cache = &self.connections.document;
            let mut doc = cache.take(transaction)?;
            user_document::merge(transaction, &mut doc, other)?;
            cache.keep(transaction, doc)?;
            course_keys::settle(transaction)
        })?;
        // A copy of an older format brings session changes of that format.
        self.convert_legacy_sessions(source)
    }

    /// Restores `state` as this device's newest edits, the way document apps
    /// restore a version: each record it holds is written back, and each
    /// record it lacks is deleted. Other devices then merge it field by
    /// field, so edits they made meanwhile to other fields survive. `head`,
    /// another copy known to hold newer edits, is merged first.
    pub fn restore(
        &self,
        mut state: AutoCommit,
        mut head: Option<AutoCommit>,
        source: WorkspaceChangeSource,
    ) -> Result<(), DataError> {
        self.write(Some(source), |transaction| {
            restore_state(transaction, &mut state, head.as_mut())
        })?;
        self.convert_sessions(source, true)
    }

    /// What `restore` would change here: the restore itself runs, is compared
    /// with what was there, and is rolled back.
    pub fn preview_restore(
        &self,
        mut state: AutoCommit,
        mut head: Option<AutoCommit>,
    ) -> Result<RestoreChanges, DataError> {
        enum DryRun {
            Done(RestoreChanges),
            Failed(DataError),
        }
        impl From<DataError> for DryRun {
            fn from(error: DataError) -> Self {
                Self::Failed(error)
            }
        }
        // What a part reads without a record can come from any field.
        let (workspace, school) = self.load_reads()?;
        let mut writer = self.connections.writer();
        let ran = commit_on(&mut writer, |transaction| {
            let before = restore_preview::shown(transaction, &workspace, &school.rooms)?;
            restore_state(transaction, &mut state, head.as_mut())?;
            user_document::refresh(transaction)?;
            let after = restore_preview::shown(transaction, &workspace, &school.rooms)?;
            // An error is what rolls a write back.
            Err::<(), _>(DryRun::Done(restore_preview::changes(&before, &after)))
        });
        match ran {
            Err(DryRun::Done(changes)) => Ok(changes),
            Err(DryRun::Failed(error)) => Err(error),
            Ok(_) => Err(DataError::storage("a restore preview was committed")),
        }
    }
}

fn restore_state(
    transaction: &Transaction<'_>,
    state: &mut AutoCommit,
    head: Option<&mut AutoCommit>,
) -> Result<(), DataError> {
    document::check_format(state)?;
    user_document::refresh(transaction)?;
    let mut doc = user_document::load(transaction)?;
    if let Some(head) = head {
        user_document::merge(transaction, &mut doc, head)?;
    }
    let device = read_setting(transaction, "deviceId")?
        .and_then(|id| id.as_str().map(str::to_owned))
        .ok_or_else(|| DataError::storage("device id missing"))?;
    let mut edits = Vec::new();
    for table in USER_BACKUP_TABLES {
        // The copy's courses are resolved first: they can move this store's.
        let TableRows { rows: restored, records: unread } = backup_rows(transaction, state, table)?;
        let TableRows { rows: held, records } =
            user_document::read_table(transaction, &mut doc, table)?;
        for (id, copy) in &restored {
            let current = held.get(id);
            if !copy.readable || !not_deleted(&copy.row) {
                continue;
            }
            let previous = current.map(|held| &held.row);
            let mut next = user_document::units(transaction, table, &copy.row)?;
            if let Some(current) = current {
                let before = user_document::synced(transaction, table, &current.row)?;
                keep_new_fields(table, &before, &copy.record, &mut next);
            }
            // What the copy says was cleared and this device never saw is
            // cleared here too: an older copy could still bring it.
            let known = |unit: &str| current.is_some_and(|held| held.record.0.contains_key(unit));
            let fields = copy.record.0.iter();
            let cleared = fields
                .filter(|(unit, edit)| edit.value.is_null() && *unit != DELETED && !known(unit))
                .map(|(unit, _)| unit.clone())
                .collect();
            edits.extend(user_document::edits(
                transaction,
                table,
                current,
                previous,
                (&copy.row, next),
                &cleared,
            )?);
        }
        for (id, current) in &held {
            let gone = |copy: &Held| copy.readable && !not_deleted(&copy.row);
            let written = current.names.iter().any(|name| unread.contains_key(name));
            if current.readable
                && not_deleted(&current.row)
                && !written
                && restored.get(id).is_none_or(gone)
            {
                let held = Some(current);
                edits.push(user_document::deletion(transaction, table, id, held, &current.row)?);
            }
        }
        for (name, copy) in unread {
            edits.extend(field_edits(table, &name, records.get(&name), &copy));
        }
    }
    for table in extra_tables(state)? {
        let now = app_infra::clock::now();
        let held = document::records_at(&mut doc, &table, now)?;
        for (name, copy) in document::records_at(state, &table, now)? {
            edits.extend(field_edits(&table, &name, held.get(&name), &copy));
        }
    }
    edits.extend(restored_settings(&mut doc, state)?);
    user_document::write(transaction, &mut doc, edits, (&device, Origin::Restore))?;
    course_keys::settle(transaction)?;
    Ok(())
}

/// Keep each raw record only if none of the readable rows represents it.
fn backup_rows(
    transaction: &Transaction<'_>,
    doc: &mut AutoCommit,
    table: &str,
) -> Result<TableRows, DataError> {
    let mut found = user_document::read_table(transaction, doc, table)?;
    for held in found.rows.values().filter(|held| held.readable) {
        for name in &held.names {
            found.records.remove(name);
        }
    }
    Ok(found)
}

fn extra_tables(doc: &AutoCommit) -> Result<BTreeSet<String>, DataError> {
    let mut tables = document::tables(doc)?;
    tables.retain(|table| table != SETTINGS && !USER_BACKUP_TABLES.contains(&table.as_str()));
    Ok(tables)
}

/// An older copy cannot clear a field it never knew. A recorded null can.
fn keep_new_fields(kind: &str, before: &Value, copy: &Record, next: &mut Units) {
    local_edit::keep_unread(kind, before, next);
    next.retain(|unit, _| copy.0.get(unit).is_none_or(|edit| !edit.value.is_null()));
}

fn setting_value(key: &str, record: &Record) -> Value {
    record.row(key).remove("value").unwrap_or(Value::Null)
}

/// Restore just the fields named in the copy, including explicit clears.
/// This also works for a record that has no readable row here.
fn field_edits(
    table: &str,
    name: &str,
    current: Option<&Record>,
    copy: &Record,
) -> Vec<(String, Value)> {
    let mut edits = Vec::new();
    for (unit, edit) in copy.0.iter().filter(|(unit, _)| *unit != DELETED) {
        let value = current
            .and_then(|current| current.0.get(unit))
            .map(|edit| &edit.value);
        if value != Some(&edit.value) {
            edits.push((field_key(table, name, unit), edit.value.clone()));
        }
    }
    // Writing other fields after a deletion would bring the record back.
    let deleted = copy.deleted_at();
    if deleted != current.and_then(Record::deleted_at) || (deleted.is_some() && !edits.is_empty()) {
        edits.push((field_key(table, name, DELETED), json!(deleted)));
    }
    edits
}

/// What the settings of `state` change in `doc`.
fn restored_settings(
    doc: &mut AutoCommit,
    state: &mut AutoCommit,
) -> Result<Vec<(String, Value)>, DataError> {
    let now = app_infra::clock::now();
    let kept = document::records_at(state, SETTINGS, now)?;
    let held = document::records_at(doc, SETTINGS, now)?;
    let previous = |key: &str| Some(Value::Object(held.get(key)?.row(key)));
    let mut edits = Vec::new();
    // A synced preference the copy lacks was at its default then (it gets a
    // record only once changed), so it goes back to it. Any other setting the
    // copy lacks keeps its current value.
    let defaults = empty_document();
    for (key, pointer) in SYNCED_PREFERENCES {
        let Some(current) = previous(key).filter(|_| !kept.contains_key(*key)) else {
            continue;
        };
        let default = defaults["settings"].pointer(pointer).cloned();
        let default = default.unwrap_or(Value::Null);
        edits.extend(user_document::setting_edits(
            key,
            Some(&current),
            user_document::setting_units(key, &default),
        ));
    }
    for (key, record) in &kept {
        // Preferences are single fields with a local fallback, even when this
        // client cannot display them. An invalid academic setup has no fallback.
        if synced_preference(key).is_some() || !is_backup_setting(key) {
            edits.extend(field_edits(SETTINGS, key, held.get(key), record));
            continue;
        }
        validate_setting(key, &setting_value(key, record))?;
        let before = previous(key);
        let mut next = record.units();
        if let Some(before) = &before {
            keep_new_fields(key, before, record, &mut next);
        }
        edits.extend(user_document::setting_edits(key, before.as_ref(), next));
    }
    Ok(edits)
}

/// `table`'s rows as synced copies carry them (`course_keys::to_synced`), from
/// what the document `held` of them. A history entry without its value is a
/// clear on restore, so both come from the same record, including the fields
/// absent from SQLite.
fn synced_rows(
    transaction: &Transaction<'_>,
    table: &str,
    mut held: BTreeMap<String, Held>,
) -> Result<Vec<Value>, DataError> {
    let mut rows = Vec::new();
    let mut statement = transaction.prepare(&format!("SELECT id, rev FROM {table} ORDER BY id"))?;
    let mut visible = statement.query([])?;
    while let Some(stored) = visible.next()? {
        let id: String = stored.get(0)?;
        let rev: u64 = stored.get(1)?;
        let before = held
            .remove(&id)
            .ok_or_else(|| DataError::storage(format!("missing document record in {table}")))?;
        let mut row = before.row;
        row["rev"] = rev.into();
        row[HISTORY] = before.record.history(rev);
        course_keys::to_synced(transaction, table, &mut row)?;
        rows.push(row);
    }
    if held.values().any(|held| held.readable) {
        return Err(DataError::storage(format!("missing row in {table}")));
    }
    Ok(rows)
}
