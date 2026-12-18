use super::*;

pub(super) fn content_value(value: &Value) -> Value {
    let mut value = value.clone();
    if let Some(object) = value.as_object_mut() {
        for key in [
            "rev",
            "updatedAt",
            "updatedBy",
            "deletedAt",
            edit_history::HISTORY,
        ] {
            object.remove(key);
        }
    }
    value
}

pub(super) fn string_field<'a>(value: &'a Value, key: &str) -> Result<&'a str, DataError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| DataError::from(format!("record is missing {key}")))
}

pub(super) fn validate_contract<T: DeserializeOwned>(
    table: &str,
    value: &Value,
) -> Result<(), DataError> {
    serde_json::from_value::<T>(value.clone())
        .map(|_| ())
        .map_err(|error| DataError::from(format!("{table} validation failed: {error}")))
}

/// Domain rules every local writer (workspace intents, MCP, scheduler) must
/// meet beyond the wire shape. Synced and imported rows are only shape-checked;
/// read models skip and report a stored record they cannot evaluate.
pub(super) fn validate_local_record(table: &str, value: &Value) -> Result<(), DataError> {
    let invalid = |error: &dyn std::fmt::Display| DataError::from(format!("{table}: {error}"));
    match table {
        "manual_courses" => {
            let course = serde_json::from_value::<crate::contracts::Course>(value.clone())
                .map_err(|error| invalid(&error))?;
            match crate::schedule::course_check(&course.meetings).problem {
                None => {}
                Some(crate::schedule::MeetingProblem::Times) => {
                    return Err(invalid(&"custom meeting times are invalid"))
                }
                Some(crate::schedule::MeetingProblem::Periods) => return Err(invalid(
                    &"meeting periods must be a contiguous ascending range in the teaching periods",
                )),
            }
            Ok(())
        }
        "personal_events" => {
            let event = serde_json::from_value::<crate::contracts::PersonalEvent>(value.clone())
                .map_err(|error| invalid(&error))?;
            use crate::schedule::EventProblem;
            match crate::schedule::event_problem(
                &event.title,
                &event.days,
                &event.start_time,
                &event.end_time,
                event.color.as_deref(),
            ) {
                None => {}
                Some(EventProblem::Title) => return Err(invalid(&"title is required")),
                Some(EventProblem::Days) => return Err(invalid(&"days must be weekdays 1 to 7")),
                Some(EventProblem::Order) => {
                    return Err(invalid(&"the event must end after it starts"))
                }
                Some(EventProblem::Color) => return Err(invalid(&"color must be #rrggbb")),
            }
            Ok(())
        }
        "schedule_overrides" => {
            serde_json::from_value::<crate::contracts::ScheduleOverride>(value.clone())
                .map_err(|error| invalid(&error))?
                .validate()
                .map_err(|error| invalid(&error))
        }
        _ => Ok(()),
    }
}

/// `row` as its table's type has it, for the tables whose rows once carried
/// more: an older build kept a subscription's last fetch time and error on
/// it, which are this device's and never enter a backup or a new edit.
pub(super) fn current_shape(table: &str, row: Value) -> Result<Value, DataError> {
    if table != "subscriptions" {
        return Ok(row);
    }
    let history = row.get(edit_history::HISTORY).cloned();
    let typed: crate::contracts::Subscription = serde_json::from_value(row)
        .map_err(|error| DataError::from(format!("{table} validation failed: {error}")))?;
    let mut row = serde_json::to_value(typed).map_err(DataError::from)?;
    if row["deletedAt"].is_null() {
        if let Some(object) = row.as_object_mut() {
            object.remove("deletedAt");
        }
    }
    if let Some(history) = history {
        row[edit_history::HISTORY] = history;
    }
    Ok(row)
}

pub(super) fn validate_user_record(table: &str, value: &Value) -> Result<(), DataError> {
    contract_shape(table, value).map(|_| ())
}

/// `value` as this version's contract for `table` reads it: what it does not
/// know is left out.
fn contract_shape(table: &str, value: &Value) -> Result<Value, DataError> {
    use crate::contracts::*;
    fn shape<T: DeserializeOwned + serde::Serialize>(
        table: &str,
        value: &Value,
    ) -> Result<Value, DataError> {
        let typed = serde_json::from_value::<T>(value.clone())
            .map_err(|error| DataError::from(format!("{table} validation failed: {error}")))?;
        serde_json::to_value(typed).map_err(DataError::from)
    }
    match table {
        "manual_courses" => shape::<Course>(table, value),
        "manual_memberships" => shape::<Membership>(table, value),
        "plan_items" => shape::<PlanItem>(table, value),
        "personal_events" => shape::<PersonalEvent>(table, value),
        "calendar_exceptions" => shape::<CalendarException>(table, value),
        "assignment_marks" => shape::<AssignmentMark>(table, value),
        "course_overrides" => shape::<CourseOverride>(table, value),
        "intensive_schedules" => shape::<IntensiveSchedule>(table, value),
        "schedule_overrides" => shape::<ScheduleOverride>(table, value),
        "subscriptions" => shape::<Subscription>(table, value),
        "scheduled_tasks" => shape::<ScheduledTask>(table, value),
        _ => Err("table has no user-data contract".into()),
    }
}

/// Writes back into `next` the fields of the stored `previous` this version
/// does not know (`approach/cloud-record-merge`): a later version wrote them,
/// and a writer that builds its row from the fields it knows must not drop
/// them. Their history entries stay with the history `record_edit` carries
/// over. A stored row this version cannot read at all is one a later version
/// reshaped; nothing of it can be told apart then, so nothing is carried.
pub(super) fn keep_unknown_fields(table: &str, previous: &Value, next: &mut Value) {
    let Ok(known) = contract_shape(table, previous) else {
        return;
    };
    let (Some(previous), Some(next)) = (previous.as_object(), next.as_object_mut()) else {
        return;
    };
    for (field, value) in previous {
        if field != edit_history::HISTORY
            && !value.is_null()
            && known.get(field).is_none()
            && !next.contains_key(field)
        {
            next.insert(field.clone(), value.clone());
        }
    }
}

pub(super) fn row_version(value: &Value) -> Result<VersionedValue, DataError> {
    let content = content_value(value);
    Ok(VersionedValue {
        hash: content_hash(&content)?,
        value: content,
        updated_at: string_field(value, "updatedAt")?.to_string(),
        updated_by: string_field(value, "updatedBy")?.to_string(),
        rev: value
            .get("rev")
            .and_then(Value::as_u64)
            .ok_or_else(|| "record is missing rev".to_string())?,
        source: value
            .pointer("/source/provider")
            .and_then(Value::as_str)
            .map(str::to_string),
        deleted_at: value
            .get("deletedAt")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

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
        offering_id.and_then(|offering| course_keys::offering_key(academic_year, offering));
    let source = match provider {
        "lms" => Some(course_keys::lms_key(external_id)),
        "kyomu" => Some(course_keys::kyomu_key(academic_year, external_id)),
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
    let key = course_keys::catalog_key(academic_year, offering_id);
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
        let target = schedule_overrides::target_key(value)?;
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
                setting[edit_history::HISTORY] = history;
            }
            Ok(setting)
        })
        .map_err(DataError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(DataError::from)?;
    Ok(rows)
}

pub(super) fn setting_version(row: &Value) -> Result<VersionedValue, DataError> {
    let value = row
        .get("value")
        .cloned()
        .ok_or_else(|| "setting row is missing value".to_string())?;
    Ok(VersionedValue {
        hash: content_hash(&value)?,
        value,
        updated_at: string_field(row, "updatedAt")?.to_string(),
        updated_by: string_field(row, "updatedBy")?.to_string(),
        rev: row
            .get("rev")
            .and_then(Value::as_u64)
            .ok_or_else(|| "setting row is missing rev".to_string())?,
        source: row
            .get("source")
            .and_then(Value::as_str)
            .map(str::to_string),
        deleted_at: row
            .get("deletedAt")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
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
    let Some(history) = row.get(edit_history::HISTORY) else {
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
        edit_history::record(key, previous.as_ref(), &mut row);
    }
    write_setting(transaction, &row)?;
    Ok(true)
}

/// Remove the LMS academic-year suffix while retaining the class section.
pub(crate) fn lms_course_code(shortname: &str) -> String {
    let shortname = shortname.trim();
    shortname
        .strip_suffix(']')
        .and_then(|s| s.rsplit_once('[').map(|(head, _)| head.trim()))
        .unwrap_or(shortname)
        .to_ascii_uppercase()
}
