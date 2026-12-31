use super::*;
use app_rules::workspace::backup::is_backup_setting;
use app_rules::workspace::course_ids;
use app_rules::workspace::records::string_field;
use app_rules::workspace::versions::setting_version;

pub(super) fn read_rows(connection: &Connection, table: &str) -> Result<Vec<Value>, DataError> {
    (tables::find(table)?.rows)(connection, "ORDER BY t.id", &[])
}

/// Form baselines come from persisted columns in the same read as the
/// displayed row. They never enter a stored record or a backup.
pub(super) fn editable_rows(connection: &Connection, table: &str) -> Result<Vec<Value>, DataError> {
    let mut rows = read_rows(connection, table)?;
    for row in &mut rows {
        let read = ["id", "rev", "updatedAt", "updatedBy", "deletedAt"].map(|key| &row[key]);
        row["editVersion"] = json!(read).to_string().into();
    }
    Ok(rows)
}

pub(super) fn read_visible_rows(
    connection: &Connection,
    table: &str,
) -> Result<Vec<Value>, DataError> {
    if matches!(
        table,
        "calendar_exceptions" | "personal_events" | "intensive_schedules" | "schedule_overrides"
    ) {
        return editable_rows(connection, table);
    }
    if !SCHOOL_CACHE_TABLES.contains(&table) {
        return read_rows(connection, table);
    }
    let listed = "WHERE t.missing_since IS NULL ORDER BY t.id";
    (tables::find(table)?.rows)(connection, listed, &[])
}

/// The internal course id of a school-facing source (`course_keys`): the
/// formal course of its offering when the registry names the subject of the
/// code it prints (`printed`) or the catalog lists, else the course its keys
/// name, else a new temporary one. Every key it names is kept for that
/// course.
pub(crate) fn resolve_course_id(
    transaction: &Transaction<'_>,
    provider: &str,
    external_id: &str,
    academic_year: i32,
    offering_id: Option<&str>,
    printed: Option<&str>,
) -> Result<String, DataError> {
    if !matches!(provider, "lms" | "kyomu" | "manual") || external_id.trim().is_empty() {
        return Err("invalid course identity source".into());
    }
    let offering =
        offering_id.and_then(|offering| course_ids::offering_key(academic_year, offering));
    let source = match provider {
        "lms" => Some(course_ids::lms_key(external_id)),
        "kyomu" => Some(course_ids::kyomu_key(academic_year, external_id)),
        // A course made on a device is known by its offering alone.
        _ => None,
    };
    let keys: Vec<String> = offering.into_iter().chain(source).collect();
    if keys.is_empty() {
        return Err("course identity requires an academic year and 9-digit offering id".into());
    }
    course_keys::resolve_printed(transaction, &keys, printed)
}

/// The internal course id of a catalog offering of `academic_year`.
pub(crate) fn offering_course_id(
    transaction: &Transaction<'_>,
    academic_year: i32,
    offering_id: &str,
) -> Result<String, DataError> {
    let key = course_ids::catalog_key(academic_year, offering_id);
    course_keys::resolve(transaction, &[key])
}

pub(crate) fn upsert_row(
    transaction: &Transaction<'_>,
    table: &str,
    row: &Value,
) -> Result<(), DataError> {
    (tables::find(table)?.save)(transaction, row)
}

pub(super) fn read_setting(connection: &Connection, key: &str) -> Result<Option<Value>, DataError> {
    let raw: Option<String> = connection
        .query_row("SELECT value FROM settings WHERE key=?1 AND deleted_at IS NULL", [key], |row| {
            row.get(0)
        })
        .optional()
        .map_err(DataError::from)?;
    raw.map(|raw| {
        serde_json::from_str(&raw).map_err(|_| DataError::storage("settings contain invalid JSON"))
    })
    .transpose()
}

pub(super) fn read_settings_export(connection: &Connection) -> Result<Vec<Value>, DataError> {
    let mut statement = connection.prepare(
        "SELECT key, value, hash, updated_at, updated_by, rev, source, deleted_at
         FROM settings WHERE key NOT LIKE 'history:%' ORDER BY key",
    )?;
    let rows = statement
        .query_map([], |row| {
            let raw: String = row.get(1)?;
            Ok(json!({
                "key": row.get::<_, String>(0)?,
                "value": serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null),
                "hash": row.get::<_, String>(2)?,
                "updatedAt": row.get::<_, String>(3)?,
                "updatedBy": row.get::<_, String>(4)?,
                "rev": row.get::<_, i64>(5)?,
                "source": row.get::<_, Option<String>>(6)?,
                "deletedAt": row.get::<_, Option<String>>(7)?
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub(super) fn write_setting(transaction: &Transaction<'_>, row: &Value) -> Result<(), DataError> {
    let incoming = setting_version(row)?;
    transaction.execute(
        "INSERT INTO settings
         (key, value, hash, updated_at, updated_by, rev, source, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, hash=excluded.hash,
         updated_at=excluded.updated_at, updated_by=excluded.updated_by,
         rev=excluded.rev, source=excluded.source, deleted_at=excluded.deleted_at",
        params![
            string_field(row, "key")?,
            serde_json::to_string(&incoming.value)?,
            incoming.hash,
            incoming.updated_at,
            incoming.updated_by,
            incoming.rev as i64,
            incoming.source,
            incoming.deleted_at
        ],
    )?;
    Ok(())
}

/// Saves a setting, in the person's document when it syncs.
pub(super) fn save_setting(
    transaction: &Transaction<'_>,
    key: &str,
    value: &Value,
    device_id: &str,
) -> Result<(), DataError> {
    save_with_cache(transaction, key, value, device_id, &user_document::Cache::default())
}

pub(super) fn save_with_cache(
    transaction: &Transaction<'_>,
    key: &str,
    value: &Value,
    device_id: &str,
    cache: &user_document::Cache,
) -> Result<(), DataError> {
    let previous = read_settings_export(transaction)?
        .into_iter()
        .find(|row| row["key"] == key);
    if is_backup_setting(key) {
        let mut next = user_document::setting_units(key, value);
        if let Some(previous) = &previous {
            local_edit::keep_unread(key, previous, &mut next);
        }
        let edits = user_document::setting_edits(key, previous.as_ref(), next);
        if edits.is_empty() {
            return Ok(());
        }
        return cache.write(transaction, cache.take(transaction)?, edits, device_id);
    }
    let live = |row: &Value| row["deletedAt"].is_null() && row["value"] == *value;
    if previous.as_ref().is_some_and(live) {
        return Ok(());
    }
    let rev = previous.map_or(0, |row| row["rev"].as_u64().unwrap_or(0)) + 1;
    write_setting(
        transaction,
        &json!({"key": key, "value": value, "source": "user", "rev": rev,
            "updatedAt": now(), "updatedBy": device_id}),
    )
}
