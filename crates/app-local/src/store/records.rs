use super::*;
use app_rules::merge::overlays::target_key;
use app_rules::workspace::backup::is_backup_setting;
use app_rules::workspace::course_ids;
use app_rules::workspace::fields::HISTORY;
use app_rules::workspace::records::string_field;
use app_rules::workspace::settings::validate_setting;
use app_rules::workspace::versions::{content_hash, row_version, setting_version};

/// Rows as stored, with the edit history a merge reads.
pub(super) fn read_rows(connection: &Connection, table: &str) -> Result<Vec<Value>, DataError> {
    let sql = format!("SELECT value FROM {table} ORDER BY id");
    read_json_rows(connection, table, &sql, [])
}

/// Rows as views show them: the edit history is for merging only.
fn shown_rows(connection: &Connection, table: &str) -> Result<Vec<Value>, DataError> {
    let sql = format!("SELECT json_remove(value, '$.history') FROM {table} ORDER BY id");
    read_json_rows(connection, table, &sql, [])
}

/// Form baselines come from persisted columns in the same read as the
/// displayed row. They never enter a stored record or a backup.
pub(super) fn editable_rows(
    connection: &Connection,
    table: &str,
    filter: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<Value>, DataError> {
    // Concatenation makes the JSON array an opaque text token inside the row.
    let sql = format!(
        "SELECT json_set(json_remove(value, '$.history'), '$.editVersion',
             json_array(id, rev, updated_at, updated_by, deleted_at, hash) || '')
         FROM {table} {filter} ORDER BY id"
    );
    read_json_rows(connection, table, &sql, params)
}

pub(super) fn read_visible_rows(
    connection: &Connection,
    table: &str,
) -> Result<Vec<Value>, DataError> {
    if table == "schedule_overrides" {
        return schedule_overrides::read_effective(connection);
    }
    if matches!(
        table,
        "calendar_exceptions" | "personal_events" | "intensive_schedules"
    ) {
        return editable_rows(connection, table, "", []);
    }
    if !SCHOOL_CACHE_TABLES.contains(&table) {
        return shown_rows(connection, table);
    }
    let sql = format!("SELECT value FROM {table} WHERE missing_since IS NULL ORDER BY id");
    read_json_rows(connection, table, &sql, [])
}

pub(super) fn read_json_rows(
    connection: &Connection,
    table: &str,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<Value>, DataError> {
    let mut statement = connection.prepare(sql).map_err(DataError::from)?;
    let rows = statement
        .query_map(params, |row| row.get::<_, String>(0))
        .map_err(DataError::from)?
        .map(|row| {
            let raw = row.map_err(DataError::from)?;
            serde_json::from_str(&raw)
                .map_err(|_| DataError::storage(format!("{table} contains invalid JSON")))
        })
        .collect();
    rows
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

type StoredRow = (String, u64, String, String, Option<String>, Option<String>);

pub(super) fn read_stored_row(
    transaction: &Transaction<'_>,
    table: &str,
    id: &str,
) -> Result<Option<StoredRow>, DataError> {
    let sql = format!(
        "SELECT hash, rev, updated_at, updated_by, source, deleted_at FROM {table} WHERE id=?1"
    );
    transaction
        .query_row(&sql, [id], |row| {
            Ok((
                row.get(0)?,
                row.get::<_, i64>(1)? as u64,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .optional()
        .map_err(DataError::from)
}

pub(super) fn upsert_row(
    transaction: &Transaction<'_>,
    table: &str,
    value: &Value,
    force: bool,
) -> Result<bool, DataError> {
    let id = string_field(value, "id")?;
    let version = row_version(value)?;
    if let Some((stored_hash, stored_rev, _, _, _, stored_deleted)) =
        read_stored_row(transaction, table, id)?
    {
        if !force && stored_rev == version.rev {
            return Ok(false);
        }
        // A stale in-memory copy never rolls back a newer stored version
        // (school imports bump rev behind the open window's back).
        if !force && version.rev < stored_rev {
            return Ok(false);
        }
        if !force && stored_hash == version.hash && stored_deleted == version.deleted_at {
            return Ok(false);
        }
    }
    let previous_target = if table == "schedule_overrides" {
        transaction
            .query_row(
                "SELECT json_extract(value, '$.targetKey') FROM schedule_overrides WHERE id=?1",
                [id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
    } else {
        None
    };
    let raw = serde_json::to_string(value).map_err(DataError::from)?;
    let sql = format!(
        "INSERT INTO {table}
         (id, value, hash, updated_at, updated_by, rev, source, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(id) DO UPDATE SET
           value=excluded.value, hash=excluded.hash, updated_at=excluded.updated_at,
           updated_by=excluded.updated_by, rev=excluded.rev, source=excluded.source,
           deleted_at=excluded.deleted_at"
    );
    transaction
        .execute(
            &sql,
            params![
                id,
                raw,
                version.hash,
                version.updated_at,
                version.updated_by,
                version.rev as i64,
                version.source,
                version.deleted_at
            ],
        )
        .map_err(DataError::from)?;
    index_overlay_columns(transaction, Some((table, id)))?;
    if table == "schedule_overrides" {
        let target = target_key(value)?;
        if let Some(previous) = previous_target
            .as_deref()
            .filter(|previous| *previous != target)
        {
            schedule_overrides::update_lookup(transaction, previous)?;
        }
        schedule_overrides::update_lookup(transaction, target)?;
    }
    Ok(true)
}

/// Keeps the columns an overlay is found by (its source key, and the rest the
/// table indexes) in step with its JSON (a schedule override's target key has
/// its own winner rule, `schedule_overrides::update_lookup`), for one row or, with
/// `None`, every row. Whatever wrote the row (an edit, a cloud merge, a
/// restore, a course merge), the next edit then finds it. A row whose key
/// another row already holds keeps its columns.
pub(super) fn index_overlay_columns(
    transaction: &Transaction<'_>,
    row: Option<(&str, &str)>,
) -> Result<(), DataError> {
    const COLUMNS: &[(&str, &str)] = &[
        (
            "course_overrides",
            "source_key=json_extract(value,'$.sourceKey'),
             course_id=json_extract(value,'$.courseId'),
             title=json_extract(value,'$.title'),
             instructor=json_extract(value,'$.instructor'),
             color=json_extract(value,'$.color')",
        ),
        (
            "assignment_marks",
            "source_key=json_extract(value,'$.sourceKey'),
             assignment_id=json_extract(value,'$.assignmentId'),
             hidden=COALESCE(json_extract(value,'$.hidden'),0),
             completed_at=json_extract(value,'$.completedAt')",
        ),
    ];
    for (table, columns) in COLUMNS {
        match row {
            Some((written, id)) if written == *table => {
                transaction.execute(
                    &format!("UPDATE OR IGNORE {table} SET {columns} WHERE id=?1"),
                    [id],
                )?;
            }
            Some(_) => {}
            None => {
                transaction.execute(&format!("UPDATE OR IGNORE {table} SET {columns}"), [])?;
            }
        }
    }
    Ok(())
}

pub(super) fn read_setting(connection: &Connection, key: &str) -> Result<Option<Value>, DataError> {
    let raw: Option<String> = connection
        .query_row(
            "SELECT value FROM settings WHERE key=?1 AND deleted_at IS NULL",
            [key],
            |row| row.get(0),
        )
        .optional()
        .map_err(DataError::from)?;
    raw.map(|raw| {
        serde_json::from_str(&raw).map_err(|_| DataError::storage("settings contain invalid JSON"))
    })
    .transpose()
}

pub(super) fn read_settings_export(connection: &Connection) -> Result<Vec<Value>, DataError> {
    let mut statement = connection
        .prepare(
            "SELECT key, value, hash, updated_at, updated_by, rev, source, deleted_at,
                    (SELECT kept.value FROM settings kept
                     WHERE kept.key='history:' || settings.key)
             FROM settings WHERE key NOT LIKE 'history:%' ORDER BY key",
        )
        .map_err(DataError::from)?;
    let rows = statement
        .query_map([], |row| {
            let raw: String = row.get(1)?;
            let mut setting = json!({
                "key": row.get::<_, String>(0)?,
                "value": serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null),
                "hash": row.get::<_, String>(2)?,
                "updatedAt": row.get::<_, String>(3)?,
                "updatedBy": row.get::<_, String>(4)?,
                "rev": row.get::<_, i64>(5)?,
                "source": row.get::<_, Option<String>>(6)?,
                "deletedAt": row.get::<_, Option<String>>(7)?
            });
            if let Some(history) = row
                .get::<_, Option<String>>(8)?
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            {
                setting[HISTORY] = history;
            }
            Ok(setting)
        })
        .map_err(DataError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(DataError::from)?;
    Ok(rows)
}

pub(super) fn import_setting(transaction: &Transaction<'_>, row: &Value) -> Result<(), DataError> {
    if row.get("deletedAt").is_none_or(Value::is_null) {
        validate_setting(string_field(row, "key")?, &setting_version(row)?.value)?;
    }
    write_setting(transaction, row)
}

fn write_setting(transaction: &Transaction<'_>, row: &Value) -> Result<(), DataError> {
    let key = string_field(row, "key")?;
    let incoming = setting_version(row)?;
    transaction
        .execute(
            "INSERT INTO settings
             (key, value, hash, updated_at, updated_by, rev, source, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value, hash=excluded.hash,
             updated_at=excluded.updated_at, updated_by=excluded.updated_by,
             rev=excluded.rev, source=excluded.source, deleted_at=excluded.deleted_at",
            params![
                key,
                serde_json::to_string(&incoming.value).map_err(DataError::from)?,
                incoming.hash,
                incoming.updated_at,
                incoming.updated_by,
                incoming.rev as i64,
                incoming.source,
                incoming.deleted_at
            ],
        )
        .map_err(DataError::from)?;
    keep_setting_history(transaction, key, row)
}

/// A setting's value has a row to itself, so its history has another, which
/// only this device reads (`is_backup_setting`). One an earlier version left
/// behind is told by its revision.
fn keep_setting_history(
    transaction: &Transaction<'_>,
    key: &str,
    row: &Value,
) -> Result<(), DataError> {
    let name = format!("history:{key}");
    let Some(history) = row.get(HISTORY) else {
        transaction.execute("DELETE FROM settings WHERE key=?1", [name])?;
        return Ok(());
    };
    transaction.execute(
        "INSERT OR REPLACE INTO settings
         (key, value, hash, updated_at, updated_by, rev, source, deleted_at)
         VALUES (?1, ?2, '', ?3, ?4, ?5, NULL, NULL)",
        params![
            name,
            serde_json::to_string(history)?,
            string_field(row, "updatedAt")?,
            string_field(row, "updatedBy")?,
            row["rev"].as_i64().unwrap_or(0),
        ],
    )?;
    Ok(())
}

/// A default every device starts with, which is no one's edit.
pub(super) fn seed_setting(
    transaction: &Transaction<'_>,
    key: &str,
    value: &Value,
    device_id: &str,
) -> Result<(), DataError> {
    write_setting(
        transaction,
        &json!({
            "key": key,
            "value": value,
            "updatedAt": now(),
            "updatedBy": device_id,
            "rev": 1,
            "source": "user"
        }),
    )
}

pub(super) fn save_setting(
    transaction: &Transaction<'_>,
    key: &str,
    value: &Value,
    device_id: &str,
) -> Result<bool, DataError> {
    let hash = content_hash(value)?;
    let existing: Option<(String, i64)> = transaction
        .query_row(
            "SELECT hash, rev FROM settings WHERE key=?1",
            [key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(DataError::from)?;
    if existing.as_ref().is_some_and(|(stored, _)| stored == &hash)
        && read_setting(transaction, key)?.is_some()
    {
        return Ok(false);
    }
    let previous = if is_backup_setting(key) {
        read_settings_export(transaction)?
            .into_iter()
            .find(|row| row["key"] == key)
    } else {
        None
    };
    let mut row = json!({
        "key": key,
        "value": value,
        "hash": hash,
        "updatedAt": now(),
        "updatedBy": device_id,
        "rev": existing.map_or(1, |(_, rev)| rev + 1),
        "source": "user"
    });
    if is_backup_setting(key) {
        app_rules::merge::edit_history::record(key, previous.as_ref(), &mut row);
    }
    write_setting(transaction, &row)?;
    Ok(true)
}
