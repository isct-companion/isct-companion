use super::*;
use app_rules::merge::document::{self, field_key, Origin, Record, DELETED, SETTINGS};
use app_rules::merge::old_copy::{self, UNREAD};
use app_rules::workspace::backup::{backup_document, is_backup_setting, USER_BACKUP_TABLES};
use app_rules::workspace::fields::HISTORY;
use app_rules::workspace::records::not_deleted;
use app_rules::workspace::settings::{synced_preference, SYNCED_PREFERENCES};
use automerge::AutoCommit;
use std::collections::BTreeMap;
use user_document::Held;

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
        let mut unread = unread_elsewhere(&mut doc)?;
        for table in USER_BACKUP_TABLES {
            let held = user_document::rows_of(&transaction, &mut doc, table)?;
            unread.insert((*table).into(), user_document::unread(&mut doc, table, &held)?);
            tables.insert((*table).into(), synced_rows(&transaction, table, held)?.into());
        }
        let records = document::records_at(&mut doc, SETTINGS, app_infra::clock::now())?;
        let mut settings = read_settings_export(&transaction)?;
        // The row of a setting this version cannot read still has the value before.
        let stale = |key: &str| {
            unread
                .get(SETTINGS)
                .is_some_and(|all| all.contains_key(key))
        };
        settings.retain(|row| {
            row["key"]
                .as_str()
                .is_some_and(|key| is_backup_setting(key) && !stale(key))
        });
        for row in &mut settings {
            if let Some(record) = row["key"].as_str().and_then(|key| records.get(key)) {
                row[HISTORY] = record.history(row["rev"].as_u64().unwrap_or(0));
            }
        }
        tables.insert(SETTINGS.into(), settings.into());
        let mut backup = backup_document(Value::String(now()), Value::Object(tables));
        let unread = unread.iter().flat_map(|(table, records)| {
            let records = records.iter();
            records.flat_map(move |(name, record)| old_copy::unread(table, name, record))
        });
        backup[UNREAD] = serde_json::to_value(unread.collect::<Vec<_>>())?;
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
        let restored = user_document::rows_of(transaction, state, table)?;
        let held = user_document::rows_of(transaction, &mut doc, table)?;
        let unread = user_document::unread(state, table, &restored)?;
        for (id, copy) in &restored {
            let current = held.get(id);
            if !copy.readable || !not_deleted(&copy.row) {
                continue;
            }
            let previous = current.map(|held| &held.row);
            let mut next = user_document::units(transaction, table, &copy.row)?;
            // An older snapshot cannot clear fields it never knew about.
            // A recorded null, in contrast, is an explicit clear.
            if let Some(current) = current {
                let mut before = user_document::synced(transaction, table, &current.row)?;
                if !current.readable {
                    // With the copy's values for what cannot be read, the rest
                    // shows which fields are a newer version's.
                    let copied = user_document::synced(transaction, table, &copy.row)?;
                    if let (Some(before), Value::Object(copied)) = (before.as_object_mut(), copied)
                    {
                        before.extend(copied);
                    }
                }
                local_edit::keep_unread(table, &before, &mut next);
                next.retain(|unit, _| {
                    copy.record
                        .0
                        .get(unit)
                        .is_none_or(|edit| !edit.value.is_null())
                });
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
        edits.extend(unread_edits(&mut doc, table, &unread)?);
    }
    for (table, unread) in unread_elsewhere(state)? {
        edits.extend(unread_edits(&mut doc, &table, &unread)?);
    }
    edits.extend(restored_settings(&mut doc, state)?);
    user_document::write(transaction, &mut doc, edits, (&device, Origin::Restore))?;
    course_keys::settle(transaction)?;
    Ok(())
}

/// What `doc` holds outside the tables this version has: the settings it cannot
/// read, and the tables only a newer version knows.
fn unread_elsewhere(
    doc: &mut AutoCommit,
) -> Result<BTreeMap<String, BTreeMap<String, Record>>, DataError> {
    let mut unread = BTreeMap::new();
    for table in document::tables(doc)? {
        if USER_BACKUP_TABLES.contains(&table.as_str()) {
            continue;
        }
        let mut records = user_document::unread(doc, &table, &BTreeMap::new())?;
        if table == SETTINGS {
            records.retain(|key, record| !is_readable_setting(key, record));
        }
        unread.insert(table, records);
    }
    Ok(unread)
}

fn is_readable_setting(key: &str, record: &Record) -> bool {
    is_backup_setting(key) && validate_setting(key, &setting_value(key, record)).is_ok()
}

fn setting_value(key: &str, record: &Record) -> Value {
    record.row(key).remove("value").unwrap_or(Value::Null)
}

/// What brings the `unread` records of a copy back into `doc`, field by field.
/// A field the copy does not name stays: this version cannot tell whether the
/// copy is older than the field.
fn unread_edits(
    doc: &mut AutoCommit,
    table: &str,
    unread: &BTreeMap<String, Record>,
) -> Result<Vec<(String, Value)>, DataError> {
    let held = document::records_at(doc, table, app_infra::clock::now())?;
    let mut edits = Vec::new();
    for (name, copy) in unread {
        if copy.deleted_at().is_some() {
            continue;
        }
        let current = held.get(name);
        for (unit, edit) in copy.0.iter().filter(|(unit, _)| *unit != DELETED) {
            let value = current
                .and_then(|current| current.0.get(unit))
                .map(|edit| &edit.value);
            if value != Some(&edit.value) {
                edits.push((field_key(table, name, unit), edit.value.clone()));
            }
        }
        if current.is_some_and(|current| current.deleted_at().is_some()) {
            edits.push((field_key(table, name, DELETED), Value::Null));
        }
    }
    Ok(edits)
}

/// What the readable settings of `state` change in `doc`.
fn restored_settings(
    doc: &mut AutoCommit,
    state: &mut AutoCommit,
) -> Result<Vec<(String, Value)>, DataError> {
    let now = app_infra::clock::now();
    let kept = document::records_at(state, SETTINGS, now)?;
    let held = document::records_at(doc, SETTINGS, now)?;
    let held = |key: &str| Some(Value::Object(held.get(key)?.row(key)));
    let mut edits = Vec::new();
    // A synced preference the copy lacks was at its default then (it gets a
    // record only once changed), so it goes back to it. Any other setting the
    // copy lacks keeps its current value.
    let defaults = empty_document();
    for (key, pointer) in SYNCED_PREFERENCES {
        let Some(current) = held(key).filter(|_| !kept.contains_key(*key)) else {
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
        if is_readable_setting(key, record) {
            edits.extend(user_document::setting_edits(key, held(key).as_ref(), record.units()));
        } else if is_backup_setting(key) && synced_preference(key).is_none() {
            // The academic setup has no default to fall back to, and one this
            // version cannot read could not be corrected here either.
            validate_setting(key, &setting_value(key, record))?;
        }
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
