//! Initial document from defaults or the store that predates Automerge.
use super::*;
use app_rules::workspace::fields::HISTORY;

/// Makes the document of an older store's rows, which still are JSON in
/// `value` of `json_tables`. An interrupted first launch may be empty.
/// Do not discard nonempty rows if the device identity is missing.
pub(in crate::store) fn convert_older(
    transaction: &Transaction<'_>,
    json_tables: &[&str],
) -> Result<(), DataError> {
    if exists(transaction)? {
        return Ok(());
    }
    if read_setting(transaction, "deviceId")?.is_none() {
        for table in
            json_tables
                .iter()
                .copied()
                .chain(["synced_settings", "local_settings", "user_changes"])
        {
            if transaction.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {table})"), [], |r| {
                r.get::<_, bool>(0)
            })? {
                return Err(DataError::storage("Missing device identity in an existing store"));
            }
        }
        return Ok(());
    }
    convert(transaction, json_tables)
}

pub(super) fn exists(transaction: &Transaction<'_>) -> Result<bool, DataError> {
    Ok(
        transaction
            .query_row("SELECT EXISTS(SELECT 1 FROM user_document)", [], |row| row.get(0))?,
    )
}

/// Stores a document of the synced settings and the JSON rows of `tables`, as
/// any older copy is converted. The tables are stale until generated from it.
pub(super) fn convert(
    transaction: &Transaction<'_>,
    json_tables: &[&str],
) -> Result<(), DataError> {
    if transaction
        .query_row("SELECT EXISTS(SELECT 1 FROM user_changes)", [], |r| r.get::<_, bool>(0))?
    {
        return Err(DataError::storage("Missing checkpoint for stored user changes"));
    }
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
    if let Some(old) =
        stored_setting(transaction, app_rules::workspace::settings::LEGACY_PREFERENCES)?
    {
        settings.push(old);
    }
    for row in &mut settings {
        let kept: Option<String> = transaction
            .query_row(
                "SELECT value FROM local_settings WHERE key='history:' || ?1",
                [string_field(row, "key")?],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(history) = kept {
            row[HISTORY] = serde_json::from_str(&history)
                .map_err(|_| DataError::storage("Invalid history for a stored setting"))?;
        }
    }
    tables.insert(SETTINGS.into(), settings.into());
    let mut doc = old_copy::convert(&json!({"tables": tables}))?;
    transaction
        .execute("INSERT INTO user_document (id, data, stale) VALUES (1, ?1, 1)", [doc.save()])?;
    transaction.execute("DELETE FROM local_settings WHERE key LIKE 'history:%'", [])?;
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
