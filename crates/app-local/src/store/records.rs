use super::*;
use app_rules::merge::document;
use app_rules::workspace::backup::is_backup_setting;
use app_rules::workspace::course_ids;
use app_rules::workspace::records::string_field;
use app_rules::workspace::versions::setting_version;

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

/// Physical ownership is local. Replicas always use the wire name `settings`.
pub(super) fn setting_table_name(key: &str) -> &'static str {
    if is_backup_setting(key) {
        "synced_settings"
    } else if key == "kyomuAcademicIdentity" || key.starts_with("kyomuSearchOptions:") {
        "school_identity"
    } else {
        "local_settings"
    }
}

pub(super) fn read_setting(connection: &Connection, key: &str) -> Result<Option<Value>, DataError> {
    let table = setting_table_name(key);
    let raw: Option<String> = connection
        .prepare_cached(&format!("SELECT value FROM {table} WHERE key=?1 AND deleted_at IS NULL"))?
        .query_row([key], |row| row.get(0))
        .optional()?;
    raw.map(|raw| {
        serde_json::from_str(&raw).map_err(|_| DataError::storage("settings contain invalid JSON"))
    })
    .transpose()
}

const SETTING_FIELDS: &str = "key, value, hash, updated_at, updated_by, rev, source, deleted_at";

fn setting_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let raw: String = row.get(1)?;
    let value: Value = serde_json::from_str(&raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, error.into())
    })?;
    Ok(json!({
        "key": row.get::<_, String>(0)?,
        "value": value,
        "hash": row.get::<_, String>(2)?,
        "updatedAt": row.get::<_, String>(3)?,
        "updatedBy": row.get::<_, String>(4)?,
        "rev": row.get::<_, i64>(5)?,
        "source": row.get::<_, Option<String>>(6)?,
        "deletedAt": row.get::<_, Option<String>>(7)?
    }))
}

/// Includes a cleared row, whose revision a subsequent write must advance.
pub(super) fn stored_setting(
    connection: &Connection,
    key: &str,
) -> Result<Option<Value>, DataError> {
    let table = setting_table_name(key);
    let sql = format!("SELECT {SETTING_FIELDS} FROM {table} WHERE key=?1");
    Ok(connection
        .prepare_cached(&sql)?
        .query_row([key], setting_row)
        .optional()?)
}

pub(super) fn read_settings_export(connection: &Connection) -> Result<Vec<Value>, DataError> {
    let sql = format!("SELECT {SETTING_FIELDS} FROM synced_settings ORDER BY key");
    let mut statement = connection.prepare(&sql)?;
    let records = statement
        .query_map([], setting_row)?
        .collect::<Result<_, _>>()?;
    Ok(records)
}

pub(super) fn write_setting(transaction: &Transaction<'_>, row: &Value) -> Result<(), DataError> {
    let incoming = setting_version(row)?;
    let key = string_field(row, "key")?;
    let table = setting_table_name(key);
    transaction.execute(
        &format!(
            "INSERT INTO {table}
         (key, value, hash, updated_at, updated_by, rev, source, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, hash=excluded.hash,
         updated_at=excluded.updated_at, updated_by=excluded.updated_by,
         rev=excluded.rev, source=excluded.source, deleted_at=excluded.deleted_at"
        ),
        params![
            key,
            serde_json::to_string(&incoming.value)?,
            incoming.hash,
            incoming.updated_at,
            incoming.updated_by,
            i64::try_from(incoming.rev)
                .map_err(|_| DataError::storage("invalid setting revision"))?,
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
    let previous = stored_setting(transaction, key)?;
    if is_backup_setting(key) {
        let mut next = user_document::setting_units(key, value);
        if let Some(previous) = &previous {
            local_edit::keep_unread(key, previous, &mut next);
        }
        let edits = user_document::setting_edits(key, previous.as_ref(), next);
        if edits.is_empty() {
            return Ok(());
        }
        // An unsupported preference leaves the last readable value on screen.
        // Editing that fallback must not overwrite the other device's value.
        let mut doc = cache.take(transaction)?;
        let held =
            document::select(&mut doc, document::SETTINGS, Some(key), app_infra::clock::now())?;
        if let Some(record) = held.get(key) {
            if validate_setting(key, record.row(key).get("value").unwrap_or(&Value::Null)).is_err()
            {
                return Err(DataError::Compatibility(format!("cannot edit setting {key}")));
            }
        }
        return cache.write(transaction, doc, edits, device_id);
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
