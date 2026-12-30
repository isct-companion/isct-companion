//! Course references in stored records, including the course part of a weekly session key.

use super::super::*;
use app_rules::workspace::dates::parse_civil_date;
use app_rules::workspace::records::{content_value, string_field};
use app_rules::workspace::versions::content_hash;

const SYNCED_TABLES: &[&str] = &[
    "manual_memberships",
    "plan_items",
    "intensive_schedules",
    "schedule_overrides",
    "course_overrides",
    "session_records",
];
const CACHE_TABLES: &[&str] = &["assignments", "lms_items", "exams"];

pub(super) fn map_synced(
    table: &str,
    row: &mut Value,
    mut map: impl FnMut(&str) -> Result<String, DataError>,
) -> Result<(), DataError> {
    if !SYNCED_TABLES.contains(&table) {
        return Ok(());
    }
    map_field(row, "courseId", &mut map)?;
    if table == "schedule_overrides" {
        if let Some(base) = row.get_mut("base") {
            map_field(base, "courseId", &mut map)?;
        }
        if let Some((course, session)) = weekly_target(row) {
            row["targetKey"] = format!("{}-weekly-{session}", map(course)?).into();
        }
    }
    Ok(())
}

fn map_field(
    row: &mut Value,
    key: &str,
    map: &mut impl FnMut(&str) -> Result<String, DataError>,
) -> Result<(), DataError> {
    let reference = row.get(key).and_then(Value::as_str);
    if let Some(reference) = reference.filter(|id| !id.is_empty()) {
        row[key] = map(reference)?.into();
    }
    Ok(())
}

fn weekly_target(row: &Value) -> Option<(&str, &str)> {
    if row["targetKind"] == "exam" {
        return None;
    }
    let (course, session) = row["targetKey"].as_str()?.rsplit_once("-weekly-")?;
    let (index, date) = session.split_once('-')?;
    (!course.is_empty() && index.parse::<usize>().is_ok() && parse_civil_date(date).is_ok())
        .then_some((course, session))
}

/// Rewrites the references of cached school rows in the transaction that moves
/// the course's keys. They are the same facts: revisions and clocks stay put.
pub(super) fn move_cached(
    transaction: &Transaction<'_>,
    from: &str,
    into: &str,
) -> Result<(), DataError> {
    for table in CACHE_TABLES {
        if tables::find(table).is_some() {
            // Without its hash the next read writes the row again, as its own.
            transaction.execute(
                &format!("UPDATE {table} SET course_id=?2, hash='' WHERE course_id=?1"),
                [from, into],
            )?;
            continue;
        }
        let rows = read_json_rows(
            transaction,
            table,
            &format!("SELECT value FROM {table} WHERE json_extract(value, '$.courseId')=?1"),
            [from],
        )?;
        for mut row in rows {
            row["courseId"] = into.into();
            let hash = content_hash(&content_value(&row))?;
            transaction.execute(
                &format!("UPDATE {table} SET value=?2, hash=?3 WHERE id=?1"),
                params![
                    string_field(&row, "id")?,
                    serde_json::to_string(&row)?,
                    hash
                ],
            )?;
        }
    }
    Ok(())
}
