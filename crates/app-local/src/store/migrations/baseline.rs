//! The transition to user format 11 and school formats 21/22. All copies,
//! checks and the version change share the opening IMMEDIATE transaction.
use super::*;
use crate::store::{catalog_store, setting_table_name};
use app_rules::workspace::backup::USER_BACKUP_TABLES;

fn has_column(tx: &Transaction<'_>, table: &str, column: &str) -> Result<bool, DataError> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",
        [table, column],
        |row| row.get(0),
    )?)
}

/// Keep the original values and timestamps until old preferences and their
/// history have been turned into a document. A newer local key stays local.
pub(super) fn split_settings(tx: &Transaction<'_>) -> Result<(), DataError> {
    tx.execute_batch(USER_SCHEMA)?;
    tx.execute_batch(IDENTITY_SCHEMA)?;
    if !has_column(tx, "settings", "key")? {
        return Ok(());
    }
    let keys = tx
        .prepare("SELECT key FROM settings")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for key in keys {
        let table = setting_table_name(&key);
        tx.execute(&format!(
            "INSERT INTO {table}(key,value,hash,updated_at,updated_by,rev,source,deleted_at)
             SELECT key,value,hash,updated_at,updated_by,rev,source,deleted_at FROM settings WHERE key=?1"
        ), [key])?;
    }
    tx.execute_batch("DROP TABLE settings")?;
    Ok(())
}

/// Collect the original ordering before either the old JSON tables or the
/// redundant department column goes. The same code can occur in two groups.
pub(super) fn remember_guide_order(tx: &Transaction<'_>) -> Result<(), DataError> {
    tx.execute_batch(
        "CREATE TEMP TABLE guide_order(
        id TEXT PRIMARY KEY, position INTEGER NOT NULL
    ) STRICT;",
    )?;
    let list = if has_column(tx, "departments", "recommended")? {
        "d.recommended"
    } else if has_column(tx, "departments", "value")? {
        "CASE WHEN json_valid(d.value) THEN json_extract(d.value,'$.recommended') END"
    } else {
        return Ok(());
    };
    tx.execute_batch(&format!(
        "INSERT OR IGNORE INTO guide_order
         SELECT replace(d.id, ':department:', ':recommended:') || ':' ||
                json_extract(item.value,'$.code') || ':' ||
                coalesce(json_extract(item.value,'$.group'),''),
                item.key
         FROM departments d, json_each({list}) item WHERE item.type='object'"
    ))?;
    Ok(())
}

pub(super) fn user(tx: &Transaction<'_>) -> Result<(), DataError> {
    let schema = Connection::open_in_memory()?;
    create_user(&schema)?;
    let staged = stage(tx, &schema, USER_TABLES)?;
    create_user(tx)?;
    for table in staged {
        if USER_BACKUP_TABLES.contains(&table) {
            // The document already holds the fields, including those from old
            // JSON rows. Only the local revision must survive a new layout.
            tx.execute(
                &format!(
                    "INSERT INTO user_hidden_revisions (table_name, id, rev)
                     SELECT ?1, id, rev FROM {table}_json"
                ),
                [table],
            )?;
            tx.execute_batch(&format!("DROP TABLE {table}_json;"))?;
        } else {
            copy(tx, table)?;
        }
    }
    Ok(())
}

pub(super) fn school(tx: &Transaction<'_>) -> Result<(), DataError> {
    let schema = Connection::open_in_memory()?;
    create_school(&schema)?;
    let mut staged = stage(tx, &schema, CACHE_TABLES)?;
    staged.extend(stage(tx, &schema, SYNC_TABLES)?);
    tx.execute_batch(ADDED_SCHEMA)?;
    #[cfg(feature = "campus-map")]
    tx.execute_batch(CAMPUS_MAP_SCHEMA)?;
    tx.execute_batch(READ_SCHEMA)?;
    tx.execute_batch(MERGED_SCHEMA)?;
    tx.execute_batch(SYNC_SCHEMA)?;
    for table in staged {
        copy(tx, table)?;
    }
    tx.execute_batch(
        "UPDATE recommended_courses AS r
         SET position=(SELECT position FROM guide_order WHERE id=r.id)
         WHERE EXISTS(SELECT 1 FROM guide_order WHERE id=r.id);
         DROP TABLE temp.guide_order;",
    )?;
    tx.execute_batch(LOOKUP_SCHEMA)?;
    catalog_store::rebuild_index(tx)
}

/// Compare to a fresh store so changes to constraints alone also apply.
/// Tables already converted from JSON have the current definition. Skip
/// those copies, especially the catalog. Virtual tables own their storage.
fn stage(
    tx: &Transaction<'_>,
    schema: &Connection,
    tables: &[&'static str],
) -> Result<Vec<&'static str>, DataError> {
    use rusqlite::OptionalExtension;
    let definition = |db: &Connection, table: &str| {
        db.prepare_cached("SELECT sql FROM sqlite_schema WHERE type='table' AND name=?1")?
            .query_row([table], |r| r.get::<_, String>(0))
            .optional()
    };
    let mut staged = Vec::new();
    for &table in tables {
        if FTS_TABLES.contains(&table) {
            continue;
        }
        if let Some(sql) = definition(tx, table)? {
            if Some(sql) != definition(schema, table)? {
                legacy::set_aside(tx, table)?;
                staged.push(table);
            }
        }
    }
    Ok(staged)
}

/// Destination column order is independent of ALTER TABLEs in older builds.
fn copy(tx: &Transaction<'_>, table: &str) -> Result<(), DataError> {
    let columns = tx
        .prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")?
        .query_map([table], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let old = format!("{table}_json");
    let split = has_column(tx, &old, "credit_split")?;
    let position = has_column(tx, &old, "position")?;
    let source = columns
        .iter()
        .map(|column| match (table, column.as_str()) {
            ("offerings", "row_id") => "old.rowid".to_owned(),
            ("recommended_courses", "position") if !position => "0".to_owned(),
            ("merged_courses", "lecture_credits" | "exercise_credits" | "lab_credits") if split => {
                format!(
                    "json_extract(old.credit_split,'$.{}')",
                    column.trim_end_matches("_credits")
                )
            }
            _ => format!("old.\"{column}\""),
        })
        .collect::<Vec<_>>()
        .join(", ");
    tx.execute_batch(&format!(
        "INSERT INTO {table} SELECT {source} FROM {table}_json old;
         DROP TABLE {table}_json;"
    ))?;
    Ok(())
}
