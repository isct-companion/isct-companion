use super::DataError;
use app_rules::workspace::versions;
use serde_json::Value;

/// `versions::content_hash`, failing as the store does.
pub(crate) fn content_hash(value: &Value) -> Result<String, DataError> {
    Ok(versions::content_hash(value)?)
}

/// A school row a complete read found with its stored hash. A row that had
/// gone missing or been deleted is written, to bring it back; returns
/// whether it was. Otherwise nothing is written, so a read that finds
/// nothing new commits no record row and no shell hears of it. When such a
/// row was last seen follows from its key's freshness: a row that is not
/// missing was in the latest complete read of its key.
pub(crate) fn keep_unchanged(
    connection: &rusqlite::Connection,
    table: &str,
    id: &str,
    revive: bool,
    timestamp: &str,
) -> rusqlite::Result<bool> {
    if !revive {
        return Ok(false);
    }
    connection.execute(
        &format!(
            "UPDATE {table} SET last_seen_at=?2, missing_since=NULL, deleted_at=NULL,
             value=json_remove(value,'$.missingSince','$.deletedAt') WHERE id=?1"
        ),
        rusqlite::params![id, timestamp],
    )?;
    Ok(true)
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
                "UPDATE {table}
                 SET missing_since=?2,rev=rev+1,
                     value=json_set(value,'$.missingSince',?2,'$.rev',rev+1,'$.updatedAt',?2)
                 WHERE id=?1 AND missing_since IS NULL"
            ),
            rusqlite::params![id, missing.as_ref()],
        )?;
    }
    Ok(changed)
}
