//! The fields two devices changed unseen of each other, as stored
//! (`edit_history`), and settling one for the value a person chose.
use super::{edit_history::Choice, *};

/// A field in conflict, with the record it is in.
#[derive(Clone, Debug)]
pub(crate) struct StoredConflict {
    /// The record's table, or `settings`.
    pub(crate) table: String,
    pub(crate) row: Value,
    pub(crate) unit: String,
    /// The value in use, then the others.
    pub(crate) choices: Vec<Choice>,
    /// This device's id, as `Choice::by` names devices.
    pub(crate) device: String,
}

const SETTINGS: &str = "settings";

pub(super) fn read(connection: &Connection) -> Result<Vec<StoredConflict>, DataError> {
    let device = read_setting(connection, "deviceId")?
        .and_then(|id| id.as_str().map(str::to_owned))
        .unwrap_or_default();
    let mut found = Vec::new();
    let mut add = |table: &str, kind: &str, row: &Value| {
        for conflict in edit_history::conflicts(kind, row) {
            found.push(StoredConflict {
                table: table.to_owned(),
                row: row.clone(),
                unit: conflict.unit,
                choices: conflict.choices,
                device: device.clone(),
            });
        }
    };
    for table in USER_BACKUP_TABLES {
        for row in read_json_rows(
            connection,
            table,
            &format!(
                "SELECT value FROM {table}
                 WHERE COALESCE(json_extract(value, '$.history.rivals'),
                                json_extract(value, '$.history.deletion')) IS NOT NULL
                 ORDER BY id"
            ),
            [],
        )? {
            add(table, table, &row);
        }
    }
    for row in read_settings_export(connection)? {
        add(SETTINGS, string_field(&row, "key")?, &row);
    }
    Ok(found)
}

/// Settles one conflict for the value `edit` names (`Choice::edit`), as this
/// device's newest edit, which every other device takes as the answer.
pub(super) fn settle(
    transaction: &Transaction<'_>,
    table: &str,
    id: &str,
    unit: &str,
    edit: &str,
) -> Result<(), DataError> {
    let gone = || DataError::conflict(format!("{table}/{id} {unit} is no longer in conflict"));
    let (kind, row) = if table == SETTINGS {
        let row = read_settings_export(transaction)?
            .into_iter()
            .find(|row| row["key"] == id);
        (id, row)
    } else if USER_BACKUP_TABLES.contains(&table) {
        let mut rows = read_json_rows(
            transaction,
            table,
            &format!("SELECT value FROM {table} WHERE id=?1"),
            [id],
        )?;
        (table, rows.pop())
    } else {
        return Err("table is not user-owned".into());
    };
    let row = row.ok_or_else(gone)?;
    let mut next = edit_history::settled(kind, &row, unit, edit)?.ok_or_else(gone)?;
    let timestamp = now();
    next["rev"] = Value::from(row["rev"].as_u64().unwrap_or(0) + 1);
    next["updatedBy"] = read_setting(transaction, "deviceId")?
        .ok_or_else(|| DataError::storage("device id missing"))?;
    if next["deletedAt"].is_string() {
        next["deletedAt"] = timestamp.clone().into();
    } else if let Some(object) = next.as_object_mut() {
        object.remove("deletedAt");
    }
    next["updatedAt"] = timestamp.into();
    edit_history::record_settled(kind, &row, &mut next, unit);
    if table == SETTINGS {
        return import_setting(transaction, &next);
    }
    validate_user_record(table, &next)?;
    upsert_row(transaction, table, &next, true)?;
    Ok(())
}

/// Takes the newer value of every open conflict, for someone who starts to
/// be asked: what was taken for them until then is not asked about again.
pub(super) fn settle_all(transaction: &Transaction<'_>) -> Result<(), DataError> {
    loop {
        let open = read(transaction)?;
        if open.is_empty() {
            return Ok(());
        }
        // Settling whether a record stays can leave its fields to settle.
        for conflict in open {
            let id = if conflict.table == SETTINGS {
                "key"
            } else {
                "id"
            };
            let Some(newest) = conflict.choices.first() else {
                continue;
            };
            settle(
                transaction,
                &conflict.table,
                string_field(&conflict.row, id)?,
                &conflict.unit,
                &newest.edit,
            )?;
        }
    }
}
