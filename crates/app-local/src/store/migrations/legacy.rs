//! The formats shipped before the field-based store. Keep the readers
//! here so fresh stores and ordinary writes never depend on an old layout.
use super::*;
use crate::store::record::upsert;
use crate::store::school_tables::{SchoolTable, SCHOOL_TABLES};
use crate::store::{course_rooms, record_json, user_document};
use app_rules::freshness::{Dataset, Key};
use app_rules::workspace::backup::USER_BACKUP_TABLES;
use app_rules::workspace::contracts::ScheduledTask;
use serde_json::Value;
use std::collections::BTreeSet;

/// Brings school tables of an older format of this build (1/2 of 1.4.0, 3/4,
/// 5/6, 7/8, 9/10, 11/12, 13/14, 15/16, 17/18) forward in place, inside the
/// caller's transaction: every school row stays, as the columns of its table
/// ([`convert_json_rows`]), so an upgrade is not seen even offline or signed
/// out. Returns `false` for any other format (a newer one, or the other
/// build's).
///
/// Earlier schema additions include `dataset_state`'s change
/// time and due marks (3/4; a store of 3/4 may have either), the tables of
/// [`ADDED_SCHEMA`], and the campus map's in builds that have it. The sync
/// records of 教務's course search (`catalog.official`, which no longer
/// exists) go. Below 9/10 every other key falls due now, so the first sync
/// reads again what an older version stored while its rows stay on screen;
/// from 9/10 on a store holds what this format stores, beside two tables
/// nothing wrote (9/10) and, below 17/18, offerings that do not say whether
/// their syllabus is written: the course catalog alone is read again.
///
/// The offerings 教務 stored stay: they name the courses on the timetable
/// until Isct-Data's course file of their year replaces them (`apply_courses`
/// marks the ones it does not list missing), and a past year has no other
/// catalog. The courses merged from them are merged again by the first write
/// after the store opens, which its defaults are.
pub(in crate::store) fn upgrade_school(
    transaction: &Transaction<'_>,
    from: i64,
) -> Result<bool, DataError> {
    if !(1..SCHOOL_SCHEMA_VERSION).contains(&from) || from % 2 != SCHOOL_SCHEMA_VERSION % 2 {
        return Ok(false);
    }
    let columns: Vec<String> = {
        let mut statement = transaction.prepare("PRAGMA table_info(dataset_state)")?;
        let columns = statement
            .query_map([], |row| row.get(1))?
            .collect::<Result<_, _>>()?;
        columns
    };
    for column in ["changed_at", "due_marks"] {
        if !columns.iter().any(|known| known == column) {
            transaction
                .execute_batch(&format!("ALTER TABLE dataset_state ADD COLUMN {column} TEXT;"))?;
        }
    }
    transaction.execute_batch(
        "DROP TABLE IF EXISTS timetable_courses; DROP TABLE IF EXISTS memberships;",
    )?;
    transaction.execute_batch(IDENTITY_SCHEMA)?;
    transaction.execute_batch(ADDED_SCHEMA)?;
    #[cfg(feature = "campus-map")]
    transaction.execute_batch(CAMPUS_MAP_SCHEMA)?;
    transaction.execute_batch(
        "DELETE FROM dataset_state WHERE dataset='catalog.official';
         DELETE FROM sync_runs WHERE dataset='catalog.official';
         DELETE FROM school_identity WHERE key LIKE 'kyomuSearchOptions:%';",
    )?;
    baseline::remember_guide_order(transaction)?;
    convert_json_rows(transaction)?;
    transaction.execute_batch("DROP TABLE IF EXISTS merged_rows;")?;
    transaction.execute_batch(MERGED_SCHEMA)?;
    transaction.execute("DELETE FROM merge_state", [])?;
    if from < SAME_ROWS_FROM {
        let keys: Vec<(String, String)> = {
            let mut statement = transaction.prepare("SELECT dataset, key FROM dataset_state")?;
            let keys = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?;
            keys
        };
        let now = app_infra::clock::now();
        for (dataset, key) in keys {
            if let Some(dataset) = Dataset::parse(&dataset) {
                crate::store::sync_state::mark_due(transaction, &Key::new(dataset, key), now)?;
            }
        }
    }
    if from < SYLLABUS_WRITTEN_FROM {
        read_again(transaction, Dataset::Reference, "courses/")?;
    }
    baseline::school(transaction)?;
    transaction.pragma_update(None, "user_version", STORE_VERSION)?;
    Ok(true)
}

/// Makes every key of `dataset` whose name starts with `prefix` due, and
/// forgets its validator: without one a file is downloaded whole.
fn read_again(
    transaction: &Transaction<'_>,
    dataset: Dataset,
    prefix: &str,
) -> Result<(), DataError> {
    let keys: Vec<String> = transaction
        .prepare(
            "UPDATE dataset_state SET validator=NULL
             WHERE dataset=?1 AND key LIKE ?2 || '%' RETURNING key",
        )?
        .query_map([dataset.name(), prefix], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for key in keys {
        let key = Key::new(dataset, key);
        crate::store::sync_state::mark_due(transaction, &key, app_infra::clock::now())?;
    }
    Ok(())
}

/// Gives the school tables an older format kept as JSON rows their columns.
/// A row that cannot be read is left out, and what it came from is read again.
fn convert_json_rows(transaction: &Transaction<'_>) -> Result<(), DataError> {
    let mut json = Vec::new();
    for school in SCHOOL_TABLES {
        if has_json_rows(transaction, school.name)? {
            json.push(school);
        }
    }
    for school in &json {
        set_aside(transaction, school.name)?;
    }
    let room_changes = has_json_rows(transaction, "room_changes")?;
    if room_changes {
        set_aside(transaction, "room_changes")?;
    }
    transaction.execute_batch(READ_SCHEMA)?;
    if room_changes {
        course_rooms::convert(transaction)?;
        transaction.execute_batch("DROP TABLE room_changes_json;")?;
    }
    let mut unread = BTreeSet::new();
    for school in json {
        let left_out = convert_table(transaction, school)?;
        if left_out > 0 {
            log::warn!(target: "app_local::store", "{left_out} rows of {} could not be read and are fetched again", school.name);
            unread.extend(school.read_by);
        }
        transaction.execute_batch(&format!("DROP TABLE {}_json;", school.name))?;
    }
    for (dataset, prefix) in &unread {
        read_again(transaction, *dataset, prefix)?;
    }
    // A course read before marks a material it does not know as new, which one
    // that was left out here is not.
    if unread
        .iter()
        .any(|(dataset, _)| *dataset == Dataset::LmsCourse)
    {
        transaction.execute(
            "UPDATE dataset_state SET fetched_at=NULL WHERE dataset=?1",
            [Dataset::LmsCourse.name()],
        )?;
    }
    Ok(())
}

/// Whether `table` keeps its rows as JSON, as older formats did: a table with
/// a column per field is `STRICT`, and no older one was.
fn has_json_rows(transaction: &Transaction<'_>, table: &str) -> Result<bool, DataError> {
    Ok(transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_list(?1) WHERE schema='main' AND strict=0)",
        [table],
        |row| row.get(0),
    )?)
}

/// Renames a table of JSON rows to `<table>_json`. Its indexes go, so that the
/// new table can have theirs.
pub(super) fn set_aside(transaction: &Transaction<'_>, table: &str) -> Result<(), DataError> {
    let indexes: Vec<String> = transaction
        .prepare(
            "SELECT name FROM sqlite_master
             WHERE type='index' AND tbl_name=?1 AND sql IS NOT NULL",
        )?
        .query_map([table], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for index in indexes {
        transaction.execute_batch(&format!("DROP INDEX {index};"))?;
    }
    transaction.execute_batch(&format!("ALTER TABLE {table} RENAME TO {table}_json;"))?;
    Ok(())
}

/// Stores each row of `<table>_json` as the columns of `table`; returns how
/// many could not be read. Queries went by the columns beside the JSON, so
/// these say whether a row is missing or deleted.
fn convert_table(transaction: &Transaction<'_>, school: &SchoolTable) -> Result<usize, DataError> {
    let table = school.name;
    let mut left_out = 0;
    let mut statement = transaction.prepare(&format!(
        "SELECT value, hash, missing_since, deleted_at, last_seen_at FROM {table}_json"
    ))?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let mut record: Value = serde_json::from_str(&row.get::<_, String>(0)?).unwrap_or_default();
        if let Some(object) = record.as_object_mut() {
            for (field, column) in [("missingSince", 2), ("deletedAt", 3)] {
                object.insert(field.into(), row.get::<_, Option<String>>(column)?.into());
            }
            if let Some(seen) = row.get::<_, Option<String>>(4)? {
                object.insert("lastSeenAt".into(), seen.into());
            }
        }
        match (school.convert)(transaction, &record, row.get(1)?) {
            Err(DataError::InvalidInput(error)) => {
                log::warn!(target: "app_local::store", "A row was left out: {error}");
                left_out += 1;
            }
            converted => converted?,
        }
    }
    Ok(left_out)
}

/// Brings a store of an older, known user format to this one in place, inside
/// the caller's transaction (slotledger `7crxyp`): its tables gain what the
/// newer format has, and the version names the user format reached with the
/// store's school format unchanged. The rows of a store without a document
/// become one here, while their tables have the old format; the tables are
/// generated from it when the store opens (`user_document::ensure`). The
/// scheduled tasks, which are in no document, are converted here. False for a
/// format this build does not know.
pub(in crate::store) fn upgrade_user(
    transaction: &Transaction<'_>,
    from: i64,
    school: i64,
) -> Result<bool, DataError> {
    if !(OLDEST_USER_SCHEMA..USER_SCHEMA_VERSION).contains(&from) {
        return Ok(false);
    }
    baseline::split_settings(transaction)?;
    transaction.execute_batch(ADDED_USER_SCHEMA)?;
    // The old JSON rows must still exist while we convert the document.
    let json_tables = json_tables(transaction)?;
    user_document::convert_older(transaction, &json_tables)?;
    for table in json_tables {
        transaction.execute(
            &format!(
                "INSERT INTO user_hidden_revisions (table_name, id, rev)
                 SELECT ?1, id, rev FROM {table}"
            ),
            [table],
        )?;
        transaction.execute_batch(&format!("DROP TABLE {table};"))?;
    }
    let tasks = has_json_rows(transaction, "scheduled_tasks")?;
    if tasks {
        set_aside(transaction, "scheduled_tasks")?;
    }
    transaction.execute_batch(COLUMN_SCHEMA)?;
    if tasks {
        convert_tasks(transaction)?;
        transaction.execute_batch("DROP TABLE scheduled_tasks_json;")?;
    }
    baseline::user(transaction)?;
    user_document::mark_stale(transaction)?;
    transaction.pragma_update(None, "user_version", store_version(USER_SCHEMA_VERSION, school))?;
    Ok(true)
}

/// Stores the rows of `scheduled_tasks_json` as the columns of
/// `scheduled_tasks`. One that cannot be read goes to `unread_records` as it
/// was: nothing else has it.
fn convert_tasks(transaction: &Transaction<'_>) -> Result<(), DataError> {
    let mut statement =
        transaction.prepare("SELECT id, value, deleted_at FROM scheduled_tasks_json")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let raw: String = row.get(1)?;
        let mut task: Value = serde_json::from_str(&raw).unwrap_or_default();
        if let Some(object) = task.as_object_mut() {
            object.insert("deletedAt".into(), row.get::<_, Option<String>>(2)?.into());
        }
        match record_json::from_row::<ScheduledTask>(&task) {
            Ok(task) => upsert(transaction, &task)?,
            Err(error) => {
                log::warn!(target: "app_local::store", "A row was set aside: {error}");
                transaction.execute(
                    "INSERT INTO unread_records (table_name, id, value) VALUES (?1, ?2, ?3)",
                    ("scheduled_tasks", row.get::<_, String>(0)?, raw),
                )?;
            }
        }
    }
    Ok(())
}

/// The tables of the document whose rows an older format left as JSON.
fn json_tables(transaction: &Transaction<'_>) -> Result<Vec<&'static str>, DataError> {
    let mut tables = Vec::new();
    for table in USER_BACKUP_TABLES {
        if has_json_rows(transaction, table)? {
            tables.push(*table);
        }
    }
    Ok(tables)
}
