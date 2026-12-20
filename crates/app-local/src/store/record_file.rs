//! One JSON value kept durably in a SQLite file of its own, outside the store
//! and its generations. What the value says is its owner's.
use super::DataError;
use rusqlite::{Connection, OptionalExtension};
use std::path::Path;

/// The value kept at `path`, none in a file made by this call.
pub fn open(path: &Path) -> Result<Option<String>, DataError> {
    let connection = Connection::open(path)?;
    connection.execute_batch(
        "PRAGMA synchronous=FULL; CREATE TABLE IF NOT EXISTS journal (id INTEGER PRIMARY KEY CHECK(id=1), value TEXT NOT NULL)",
    )?;
    Ok(connection
        .query_row("SELECT value FROM journal WHERE id=1", [], |row| row.get(0))
        .optional()?)
}

/// Replaces the value kept at `path`, which `open` has made ready.
pub fn replace(path: &Path, value: &str) -> Result<(), DataError> {
    let connection = Connection::open(path)?;
    connection.execute_batch("PRAGMA synchronous=FULL")?;
    connection.execute(
        "INSERT INTO journal(id,value) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value",
        [value],
    )?;
    Ok(())
}
