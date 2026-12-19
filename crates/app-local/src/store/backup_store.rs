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
        let connection = database.transaction()?;
        let mut tables = Map::new();
        for table in USER_BACKUP_TABLES {
            tables.insert(
                (*table).into(),
                Value::Array(synced_rows(&connection, table)?),
            );
        }
        let settings = read_settings_export(&connection)?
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

    /// What `restore_records_with_head` would change here: the restore itself
    /// runs, is compared with what was there, and is rolled back.
    pub(crate) fn preview_restore(
        &self,
        old: &Value,
        head: Option<&Value>,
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
            restore_rows(transaction, old, head)?;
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
    let stamp = |row: &mut Value, rev: u64| {
        row["rev"] = Value::from(rev + 1);
        row["updatedAt"] = Value::String(timestamp.clone());
        row["updatedBy"] = Value::String(device.clone());
    };
    for table in USER_BACKUP_TABLES {
        let mut restored = Vec::new();
        for incoming in app_rules::merge::cloud::document_rows(old, table) {
            validate_user_record(table, incoming)?;
            let mut row = incoming.clone();
            course_keys::from_synced(transaction, table, &mut row)?;
            restored.push(row);
        }
        // Resolving an incoming offering can upgrade local aliases.
        let local = read_rows(transaction, table)?;
        for incoming in &restored {
            let current = local.iter().find(|row| row["id"] == incoming["id"]);
            if current
                .is_some_and(|current| app_rules::merge::cloud::same_content(current, incoming))
            {
                continue;
            }
            let mut stored = incoming.clone();
            stamp(
                &mut stored,
                revision(incoming).max(current.map_or(0, revision)),
            );
            app_rules::merge::edit_history::record(table, current, &mut stored);
            upsert_row(transaction, table, &stored, true)?;
        }
        for current in &local {
            if current.get("deletedAt").is_some_and(Value::is_string)
                || restored.iter().any(|row| row["id"] == current["id"])
            {
                continue;
            }
            let mut stored = current.clone();
            stamp(&mut stored, revision(current));
            stored["deletedAt"] = Value::String(timestamp.clone());
            app_rules::merge::edit_history::record(table, Some(current), &mut stored);
            upsert_row(transaction, table, &stored, true)?;
        }
        if matches!(
            *table,
            "schedule_overrides" | "course_overrides" | "assignment_marks"
        ) && !restored.is_empty()
        {
            restore_winners(transaction, table, restored, stamp)?;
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
        stamp(&mut row, revision(current));
        app_rules::merge::edit_history::record(key, Some(current), &mut row);
        import_setting(transaction, &row)?;
    }
    // Any other setting the old copy lacks keeps its current value.
    for mut incoming in kept {
        let key = string_field(&incoming, "key")?.to_owned();
        let current = local.iter().find(|row| row["key"] == key.as_str());
        if current.is_some_and(|current| current["hash"] == incoming["hash"]) {
            continue;
        }
        let rev = revision(&incoming).max(current.map_or(0, revision));
        stamp(&mut incoming, rev);
        app_rules::merge::edit_history::record(&key, current, &mut incoming);
        import_setting(transaction, &incoming)?;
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
    stamp: impl Fn(&mut Value, u64),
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
            let rev = revision(actual).max(restored_rev);
            stamp(&mut desired, rev);
            if table != "schedule_overrides" {
                desired["updatedAt"] =
                    app_rules::merge::overlays::edited_after(actual, app_infra::clock::now())?
                        .into();
            }
            let held = read_rows(transaction, table)?
                .into_iter()
                .find(|row| row["id"] == desired["id"]);
            app_rules::merge::edit_history::record(table, held.as_ref(), &mut desired);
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
    let mut rows = read_rows(connection, table)?
        .into_iter()
        .map(|row| current_shape(table, row))
        .collect::<Result<Vec<_>, _>>()?;
    for row in &mut rows {
        course_keys::to_synced(connection, table, row)?;
    }
    Ok(rows)
}
