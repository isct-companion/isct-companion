//! The user tables whose columns are their struct's fields, and the JSON rows
//! the callers that are not typed yet still take of them. A user table not
//! listed here keeps its rows as JSON in `value`.
use super::record::{columns, record, select, upsert, Column, Record};
use super::*;
use app_rules::workspace::contracts::{CourseOverride, PersonalEvent, SyncMeta};
use serde::{de::DeserializeOwned, Serialize};

record!(SyncMeta {
    edit_version: skip,
    id,
    rev,
    updated_at,
    updated_by,
    deleted_at,
});

record!(PersonalEvent in "personal_events" {
    meta: flatten,
    kind,
    term_id,
    title,
    room,
    days: json,
    start_time,
    end_time,
    color,
});

record!(CourseOverride in "course_overrides" {
    meta: flatten,
    source_key,
    course_id,
    title,
    instructor,
    color,
    lesson_log: json_or_null,
    extra_classes: json_or_null,
    rooms: json_or_null,
});

/// What callers that hold a table's name and JSON rows do with its struct.
pub(super) struct UserTable {
    pub name: &'static str,
    #[cfg_attr(not(test), allow(dead_code))]
    pub columns: fn() -> Vec<Column>,
    /// Every row, or the one with this id, ordered by id.
    pub rows: fn(&Connection, Option<&str>) -> Result<Vec<Value>, DataError>,
    /// A row as [`Self::rows`] would give it back, without the fields this
    /// version does not know.
    pub known: fn(&Value) -> Result<Value, DataError>,
    pub save: fn(&Transaction<'_>, &Value) -> Result<(), DataError>,
}

pub(super) const USER_TABLES: &[UserTable] = &[
    user_table::<PersonalEvent>(),
    user_table::<CourseOverride>(),
];

pub(super) fn find(table: &str) -> Option<&'static UserTable> {
    USER_TABLES.iter().find(|known| known.name == table)
}

const fn user_table<R: Record + Serialize + DeserializeOwned>() -> UserTable {
    UserTable {
        name: R::TABLE,
        columns: columns::<R>,
        rows: |connection, id| {
            let records = match id {
                Some(id) => select::<R>(connection, "WHERE t.id=?1", [id]),
                None => select::<R>(connection, "ORDER BY t.id", []),
            };
            records?.iter().map(to_row).collect()
        },
        known: |row| to_row(&from_row::<R>(row)?),
        save: |transaction, row| Ok(upsert(transaction, &from_row::<R>(row)?)?),
    }
}

fn from_row<R: Record + DeserializeOwned>(row: &Value) -> Result<R, DataError> {
    serde_json::from_value(row.clone())
        .map_err(|error| format!("{} validation failed: {error}", R::TABLE).into())
}

fn to_row(record: &impl Serialize) -> Result<Value, DataError> {
    let mut row = serde_json::to_value(record)?;
    normalize_optional_nulls(&mut row);
    Ok(row)
}

#[cfg(test)]
#[path = "../tests/data__user_tables.rs"]
mod tests;
