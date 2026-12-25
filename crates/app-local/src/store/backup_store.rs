use super::*;
use app_rules::workspace::backup::{backup_document, is_backup_setting, USER_BACKUP_TABLES};
use app_rules::workspace::checks::{current_shape, validate_user_record};
use app_rules::workspace::records::string_field;
use app_rules::workspace::settings::SYNCED_PREFERENCES;
use app_rules::workspace::versions::content_hash;

impl DataStore {
    /// Read every backup table from one SQLite snapshot.
    pub fn export_document(&self) -> Result<Value, DataError> {
        let mut database = self.open()?;
        let transaction = database.transaction()?;
        document(&transaction)
    }

    /// Merge under an IMMEDIATE transaction, including edits committed during
    /// the network round trip. Never replace the device's settings or identity.
    pub fn merge_cloud_data(
        &self,
        remote: &Value,
        source: WorkspaceChangeSource,
    ) -> Result<(), DataError> {
        self.write(Some(source), |transaction| {
            merge_cloud_records(transaction, remote)?;
            // Copies that name a course by external key, or an edited
            // course under an id its course has left, join the formal course.
            course_keys::settle(transaction)?;
            Ok(())
        })
    }

    /// Restores `old` as this device's newest edits, the way document apps
    /// restore a version: each record it holds is written back above every
    /// revision seen here, and each record it lacks is deleted. Other devices
    /// then merge it record by record, so edits they made meanwhile to other
    /// records survive.
    pub(crate) fn restore_records(
        &self,
        old: &Value,
        source: WorkspaceChangeSource,
    ) -> Result<(), DataError> {
        self.restore_records_with_head(old, None, source)
    }

    pub(crate) fn restore_records_with_head(
        &self,
        old: &Value,
        head: Option<&Value>,
        source: WorkspaceChangeSource,
    ) -> Result<(), DataError> {
        self.write(Some(source), |transaction| {
            restore_rows(transaction, old, head)
        })
    }

    /// Writes what `edited` changed of `original`, the export it was made
    /// from, over what is here now (`app_rules::merge::edited`).
    pub(crate) fn apply_edited(
        &self,
        original: &Value,
        edited: &Value,
        source: WorkspaceChangeSource,
    ) -> Result<(), DataError> {
        self.write(Some(source), |transaction| {
            edit_rows(transaction, original, edited)
        })
    }

    /// What `restore_records_with_head` would change here.
    pub(crate) fn preview_restore(
        &self,
        old: &Value,
        head: Option<&Value>,
    ) -> Result<RestoreChanges, DataError> {
        self.preview(|transaction| restore_rows(transaction, old, head))
    }

    /// What `apply_edited` would change here.
    pub(crate) fn preview_edited(
        &self,
        original: &Value,
        edited: &Value,
    ) -> Result<RestoreChanges, DataError> {
        self.preview(|transaction| edit_rows(transaction, original, edited))
    }

    /// `change` itself runs, is compared with what was there, and is rolled
    /// back.
    fn preview(
        &self,
        change: impl FnOnce(&Transaction<'_>) -> Result<(), DataError>,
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
            change(transaction)?;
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

/// The backup document of what `connection` reads.
fn document(connection: &Connection) -> Result<Value, DataError> {
    let mut tables = Map::new();
    for table in USER_BACKUP_TABLES {
        tables.insert(
            (*table).into(),
            Value::Array(synced_rows(connection, table)?),
        );
    }
    let settings = read_settings_export(connection)?
        .into_iter()
        .filter(|row| {
            row.get("key")
                .and_then(Value::as_str)
                .is_some_and(is_backup_setting)
        })
        .collect();
    tables.insert("settings".into(), Value::Array(settings));
    Ok(backup_document(Value::String(now()), Value::Object(tables)))
}

fn edit_rows(
    transaction: &Transaction<'_>,
    original: &Value,
    edited: &Value,
) -> Result<(), DataError> {
    let current = document(transaction)?;
    let wanted = app_rules::merge::edited::apply(original, edited, &current)?;
    restore_rows(transaction, &wanted, None)
}

fn restore_rows(
    transaction: &Transaction<'_>,
    old: &Value,
    head: Option<&Value>,
) -> Result<(), DataError> {
    if let Some(head) = head {
        merge_cloud_records(transaction, head)?;
    }
    let timestamp = now();
    let device = read_setting(transaction, "deviceId")?
        .and_then(|id| id.as_str().map(str::to_owned))
        .ok_or_else(|| DataError::storage("device id missing"))?;
    for table in USER_BACKUP_TABLES {
        let incoming_rows = app_rules::merge::cloud::document_rows(old, table);
        // Written again, a record that is the same as here would count as an
        // edit where only its stored shape is an earlier version's.
        let held = synced_rows(transaction, table)?;
        let mut restored = Vec::new();
        for incoming in incoming_rows {
            validate_user_record(table, incoming)?;
            let mut row = incoming.clone();
            course_keys::from_synced(transaction, table, &mut row)?;
            restored.push(row);
        }
        // Resolving an incoming offering can upgrade local aliases.
        let local = read_rows(transaction, table)?;
        for (incoming, synced) in restored.iter().zip(incoming_rows) {
            if held.contains(synced) {
                continue;
            }
            let current = local.iter().find(|row| row["id"] == incoming["id"]);
            let mut stored = incoming.clone();
            let rev = revision(incoming).max(current.map_or(0, revision)) + 1;
            if local_edit::restore(table, current, &mut stored, rev, &timestamp, &device)? {
                upsert_row(transaction, table, &stored, true)?;
            }
        }
        for current in &local {
            if current.get("deletedAt").is_some_and(Value::is_string)
                || restored.iter().any(|row| row["id"] == current["id"])
            {
                continue;
            }
            let mut stored = current.clone();
            stored["deletedAt"] = Value::String(timestamp.clone());
            let rev = revision(current) + 1;
            local_edit::edit(table, Some(current), &mut stored, rev, &timestamp, &device)?;
            upsert_row(transaction, table, &stored, true)?;
        }
        if matches!(
            *table,
            "schedule_overrides" | "course_overrides" | "assignment_marks"
        ) && !restored.is_empty()
        {
            restore_winners(transaction, table, restored, &timestamp, &device)?;
        }
    }
    let local = read_settings_export(transaction)?;
    let kept = backup_settings(old);
    // A synced preference the old copy lacks was at its default then
    // (it gets a record only once changed), so it goes back to it.
    let defaults = empty_workspace();
    for (key, pointer) in SYNCED_PREFERENCES {
        let Some(current) = local.iter().find(|row| row["key"] == *key) else {
            continue;
        };
        let default = defaults["settings"]
            .pointer(pointer)
            .cloned()
            .unwrap_or(Value::Null);
        if kept.iter().any(|row| row["key"] == *key) || current["value"] == default {
            continue;
        }
        let mut row = json!({"key": key, "value": default, "source": "user"});
        let rev = revision(current) + 1;
        local_edit::edit(key, Some(current), &mut row, rev, &timestamp, &device)?;
        import_setting(transaction, &row)?;
    }
    // Any other setting the old copy lacks keeps its current value.
    for mut incoming in kept {
        let key = string_field(&incoming, "key")?.to_owned();
        let current = local.iter().find(|row| row["key"] == key.as_str());
        let rev = revision(&incoming).max(current.map_or(0, revision)) + 1;
        if local_edit::restore(&key, current, &mut incoming, rev, &timestamp, &device)? {
            import_setting(transaction, &incoming)?;
        }
    }
    course_keys::settle(transaction)?;
    Ok(())
}

/// Restore the visible record too when tombstoning an omitted alias makes
/// it outrank the physical row selected in the backup.
fn restore_winners(
    transaction: &Transaction<'_>,
    table: &str,
    restored: Vec<Value>,
    timestamp: &str,
    device: &str,
) -> Result<(), DataError> {
    let current =
        app_rules::merge::overlays::winners_by_target(table, read_rows(transaction, table)?)?;
    for (key, mut desired) in app_rules::merge::overlays::winners_by_target(table, restored)? {
        let actual = current
            .get(&key)
            .ok_or_else(|| DataError::storage("restored target is missing"))?;
        if actual["id"] != desired["id"] {
            let restored_rev: u64 = transaction.query_row(
                &format!("SELECT rev FROM {table} WHERE id=?1"),
                [string_field(&desired, "id")?],
                |row| row.get(0),
            )?;
            let rev = revision(actual).max(restored_rev) + 1;
            let at = if table == "schedule_overrides" {
                timestamp.to_owned()
            } else {
                app_rules::merge::overlays::edited_after(actual, app_infra::clock::now())?
            };
            let held = read_rows(transaction, table)?
                .into_iter()
                .find(|row| row["id"] == desired["id"]);
            local_edit::restore(table, held.as_ref(), &mut desired, rev, &at, device)?;
            upsert_row(transaction, table, &desired, true)?;
        }
    }
    Ok(())
}

fn merge_cloud_records(transaction: &Transaction<'_>, remote: &Value) -> Result<(), DataError> {
    for table in USER_BACKUP_TABLES {
        // Compared as synced copies, which name courses by external key.
        let local = synced_rows(transaction, table)?;
        for incoming in app_rules::merge::cloud::document_rows(remote, table) {
            validate_user_record(table, incoming)?;
            let old = local.iter().find(|row| row["id"] == incoming["id"]);
            let mut stored = old.map_or_else(
                || incoming.clone(),
                |old| app_rules::merge::edit_history::merge(table, old, incoming),
            );
            if old != Some(&stored) {
                course_keys::from_synced(transaction, table, &mut stored)?;
                upsert_row(transaction, table, &stored, true)?;
            }
        }
    }
    let local = read_settings_export(transaction)?;
    for incoming in backup_settings(remote) {
        let key = string_field(&incoming, "key")?;
        let old = local.iter().find(|row| row["key"] == key);
        let merged = old.map_or_else(
            || incoming.clone(),
            |old| app_rules::merge::edit_history::merge(key, old, &incoming),
        );
        if old != Some(&merged) {
            import_setting(transaction, &merged)?;
        }
    }
    Ok(())
}

fn backup_settings(document: &Value) -> Vec<Value> {
    let mut settings = app_rules::merge::cloud::backup_settings(
        app_rules::merge::cloud::document_rows(document, "settings"),
    );
    for row in &mut settings {
        if let Ok(hash) = content_hash(&row["value"]) {
            row["hash"] = Value::String(hash);
        }
    }
    settings
}

fn revision(row: &Value) -> u64 {
    row["rev"].as_u64().unwrap_or(0)
}

/// `table`'s rows as synced copies carry them (`course_keys::to_synced`).
fn synced_rows(connection: &Connection, table: &str) -> Result<Vec<Value>, DataError> {
    let mut rows: Vec<Value> = read_rows(connection, table)?
        .into_iter()
        .map(|row| current_shape(table, row))
        .collect();
    for row in &mut rows {
        course_keys::to_synced(connection, table, row)?;
    }
    Ok(rows)
}
