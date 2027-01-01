use super::record::{select, upsert};
pub use super::school_tables::ReadRecord;
use super::school_tables::ReadRow;
use super::{record_json, DataError};
use app_rules::workspace::records::string_field;
use app_rules::workspace::versions;
use rusqlite::{params, Connection, OptionalExtension, Params, Transaction};
use serde_json::{json, Value};

/// `versions::content_hash`, failing as the store does.
pub fn content_hash(value: &Value) -> Result<String, DataError> {
    Ok(versions::content_hash(value)?)
}

/// Whose read wrote a school row.
#[derive(Clone, Copy)]
pub(crate) enum Origin<'a> {
    Lms,
    Kyomu,
    /// An Isct-Data file, by its hash.
    Reference(&'a str),
}

impl Origin<'_> {
    fn provider(self) -> &'static str {
        match self {
            Self::Lms => "lms",
            Self::Kyomu => "kyomu",
            Self::Reference(_) => "subscription",
        }
    }

    fn source(self) -> Value {
        match self {
            Self::Reference(hash) => json!({"provider": self.provider(), "hash": hash}),
            _ => json!({"provider": self.provider()}),
        }
    }

    /// The source key of a row that names none itself.
    fn source_key(self, table: &str, id: &str) -> Option<String> {
        match self {
            Self::Lms => None,
            Self::Kyomu => Some(format!("kyomu:default:{table}:{id}")),
            Self::Reference(_) => Some(format!("reference:{table}:{id}")),
        }
    }
}

/// The records of `R`'s table, as `t`, that the rest of the statement picks.
pub(crate) fn records<R: ReadRecord>(
    connection: &Connection,
    rest: &str,
    params: impl Params,
) -> Result<Vec<R>, DataError> {
    let rows = select::<ReadRow<R>>(connection, rest, params)?;
    Ok(rows.into_iter().map(|row| row.record).collect())
}

/// The records of `R` the school still lists.
pub(crate) fn listed<R: ReadRecord>(connection: &Connection) -> Result<Vec<R>, DataError> {
    let listed = match R::TABLE {
        "recommended_courses" => "WHERE t.missing_since IS NULL ORDER BY t.admission_year, t.department_id, t.position, t.id",
        _ => "WHERE t.missing_since IS NULL ORDER BY t.id",
    };
    records(connection, listed, [])
}

/// The fields that say who wrote a row and when it was read, not what it
/// holds: a read that finds the same content otherwise writes nothing. The
/// key's own freshness (`dataset_state.fetched_at`) says when it was read.
const READ_FIELDS: [&str; 8] = [
    "rev",
    "updatedAt",
    "updatedBy",
    "source",
    "lastSeenAt",
    "missingSince",
    "deletedAt",
    "fetchedAt",
];

/// The hash of what a row says of the school, whoever read it when.
fn read_hash(row: &Value, source_key: Option<&str>) -> Result<String, DataError> {
    let mut row = row.clone();
    if let Some(object) = row.as_object_mut() {
        for field in READ_FIELDS {
            object.remove(field);
        }
        let own = object.get("sourceKey").and_then(Value::as_str);
        if own.is_some() && own == source_key {
            object.remove("sourceKey");
        }
    }
    content_hash(&row)
}

/// Stores the row of `R` a read found, with a new revision, when it says
/// something else than the stored one, or that one had gone missing or been
/// deleted; returns whether it was written. When an unchanged row was last
/// seen follows from its key's freshness: a row that is not missing was in the
/// latest complete read of its key.
pub(crate) fn put_read_row<R: ReadRecord>(
    tx: &Transaction<'_>,
    mut row: Value,
    origin: Origin<'_>,
) -> Result<bool, DataError> {
    let table = R::TABLE;
    let id = string_field(&row, "id")?.to_owned();
    let stored: Option<(String, u64, bool)> = tx
        .prepare_cached(&format!(
            "SELECT hash, rev, missing_since IS NOT NULL OR deleted_at IS NOT NULL
             FROM {table} WHERE id=?1"
        ))?
        .query_row([&id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .optional()?;
    let source_key = origin.source_key(table, &id);
    let now = app_infra::clock::now().to_rfc3339();
    let unchanged = |hash: &str| stored.as_ref().filter(|(stored, ..)| stored == hash);
    // Most reads find what they found before, which the row as given shows.
    if let Some((_, _, gone)) = unchanged(&read_hash(&row, source_key.as_deref())?) {
        return revive(tx, table, &id, *gone, &now);
    }
    let object = row
        .as_object_mut()
        .ok_or_else(|| format!("a row of {table} must be an object"))?;
    object.remove("missingSince");
    object.remove("deletedAt");
    object.insert("rev".into(), (stored.as_ref().map_or(0, |(_, rev, _)| *rev) + 1).into());
    object.insert("updatedAt".into(), now.as_str().into());
    object.insert("updatedBy".into(), origin.provider().into());
    object.insert("source".into(), origin.source());
    object.insert("lastSeenAt".into(), now.as_str().into());
    if let Some(key) = &source_key {
        object
            .entry("sourceKey")
            .or_insert_with(|| key.as_str().into());
    }
    let mut read = record_json::from_row::<ReadRow<R>>(&row)?;
    let kept = record_json::to_row::<_, true>(&read)?;
    #[cfg(debug_assertions)]
    assert_keeps_every_field(table, &row, &kept);
    read.hash = read_hash(&kept, source_key.as_deref())?;
    if let Some((_, _, gone)) = unchanged(&read.hash) {
        return revive(tx, table, &id, *gone, &now);
    }
    upsert(tx, &read)?;
    Ok(true)
}

/// Stores a record changed here, under the hash of what it says now: the next
/// read that finds something else writes it back instead of taking it for
/// what the last one found.
pub(super) fn put_changed<R: ReadRecord>(
    connection: &Connection,
    record: R,
) -> Result<(), DataError> {
    let hash = read_hash(&record_json::to_row::<_, true>(&record)?, None)?;
    Ok(upsert(connection, &ReadRow { record, hash })?)
}

/// A field a reader gives and the struct lacks would be gone without a word.
#[cfg(debug_assertions)]
pub(super) fn assert_keeps_every_field(table: &str, given: &Value, kept: &Value) {
    let shown = |row: &Value| {
        let mut row = row.clone();
        app_rules::workspace::records::normalize_optional_nulls(&mut row);
        versions::canonical_numbers(&mut row);
        row
    };
    debug_assert_eq!(shown(given), shown(kept), "{table} does not keep a row as it was read");
}

/// Brings an unchanged row back when it had gone missing or been deleted;
/// returns whether it had. Otherwise nothing is written.
fn revive(
    connection: &Connection,
    table: &str,
    id: &str,
    gone: bool,
    timestamp: &str,
) -> Result<bool, DataError> {
    if gone {
        connection.execute(
            &format!(
                "UPDATE {table} SET last_seen_at=?2, missing_since=NULL, deleted_at=NULL
                 WHERE id=?1"
            ),
            params![id, timestamp],
        )?;
    }
    Ok(gone)
}

/// Marks absent rows within the caller's authoritative inventory scope.
/// `table` is a trusted schema name and the caller supplies the timestamp.
pub(crate) fn mark_missing_rows<T: AsRef<str>>(
    tx: &rusqlite::Transaction<'_>,
    table: &str,
    candidates: Vec<String>,
    live: &std::collections::HashSet<String>,
    mut timestamp: impl FnMut() -> T,
) -> rusqlite::Result<usize> {
    let mut changed = 0;
    for id in candidates.into_iter().filter(|id| !live.contains(id)) {
        let missing = timestamp();
        changed += tx.execute(
            &format!(
                "UPDATE {table} SET missing_since=?2, rev=rev+1, updated_at=?2
                 WHERE id=?1 AND missing_since IS NULL"
            ),
            params![id, missing.as_ref()],
        )?;
    }
    Ok(changed)
}
