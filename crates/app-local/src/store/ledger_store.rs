//! The tables of the LMS write ledger: preparations, operation records, the
//! files each names and the courses to read again. Rows in and rows out; a
//! record is a JSON value beside the columns the statements select by, and
//! what it means, how it is encoded and when it goes is the caller's.
//!
//! It is its own SQLite file, `submissions.db`, in its own store generation
//! (`super::root`). Not the store's user tables: backup and cloud sync read
//! those whole. Not its school tables: they are emptied whenever their format
//! changes. Files are rows (`preparation_files`, `operation_files`), committed
//! with what names them.
use super::{DataError, StoreKind, StoreOpenError};
use app_infra::lock::Guarded;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::{
    collections::BTreeSet,
    path::Path,
    sync::{Mutex, MutexGuard},
};

pub const FILE: &str = "submissions.db";
/// The ledger format `store-index.db` records for its generation.
pub const FORMAT: i64 = 3;

const SCHEMA: &str = r#"
CREATE TABLE preparations (
  id TEXT PRIMARY KEY, expires_at INTEGER NOT NULL, value TEXT NOT NULL
);
CREATE TABLE preparation_files (
  preparation_id TEXT NOT NULL REFERENCES preparations(id) ON DELETE CASCADE,
  name TEXT NOT NULL, sha256 TEXT NOT NULL, bytes INTEGER NOT NULL,
  PRIMARY KEY (preparation_id, name)
);
CREATE INDEX preparation_files_by_object ON preparation_files(sha256);
CREATE TABLE operations (
  id TEXT PRIMARY KEY, preparation_id TEXT NOT NULL,
  site TEXT NOT NULL, user_id INTEGER NOT NULL, assign_id INTEGER NOT NULL,
  key TEXT NOT NULL, state TEXT NOT NULL, owner TEXT NOT NULL,
  next_check INTEGER, checks INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL, value TEXT NOT NULL
);
CREATE UNIQUE INDEX operations_one_unsettled ON operations(site, user_id, assign_id)
  WHERE state NOT IN ('succeeded','failed');
CREATE INDEX operations_by_key ON operations(key);
CREATE INDEX operations_by_preparation ON operations(preparation_id);
CREATE TABLE operation_files (
  operation_id TEXT NOT NULL REFERENCES operations(id) ON DELETE CASCADE,
  name TEXT NOT NULL, sha256 TEXT NOT NULL, bytes INTEGER NOT NULL,
  PRIMARY KEY (operation_id, name)
);
CREATE INDEX operation_files_by_object ON operation_files(sha256);
CREATE TABLE refresh_outbox (
  operation_id TEXT PRIMARY KEY, lms_course_id INTEGER NOT NULL,
  revision INTEGER NOT NULL, next_attempt INTEGER NOT NULL
);
"#;

/// The states the schema's unique index leaves out, as the caller names them.
const SETTLED: &str = "('succeeded','failed')";

pub struct FileRow {
    pub name: String,
    pub sha256: String,
    pub bytes: u64,
}

pub struct PreparationRow {
    pub id: String,
    pub expires_at: i64,
    pub value: String,
    pub files: Vec<FileRow>,
}

pub struct OperationRow {
    pub id: String,
    pub preparation_id: String,
    pub site: String,
    pub user_id: u64,
    pub assign_id: u64,
    pub key: String,
    pub state: &'static str,
    pub updated_at: i64,
    pub value: String,
    pub files: Vec<FileRow>,
}

pub struct OperationChange<'a> {
    pub state: &'a str,
    pub owner: &'a str,
    pub updated_at: i64,
    pub value: &'a str,
    /// The next check of an `outcome_unknown` operation that has none queued.
    pub next_check: i64,
}

/// A course to read again after an operation settled.
pub struct Refresh {
    pub operation: String,
    pub lms_course_id: u64,
    /// The resource revision the write raised; an earlier read is not it.
    pub revision: u64,
}

pub enum Claimed<T> {
    Recorded(T),
    /// Nothing is recorded: these operations on the same site, user and
    /// assignment are not settled, oldest first.
    Unsettled(T, Vec<String>),
    /// Nothing is recorded: `make` made no operation.
    Nothing,
}

pub struct LedgerStore {
    connection: Mutex<Connection>,
    // PlanEngine polls this on every turn, even while a writer holds SQLite.
    next_due: Mutex<Option<i64>>,
}

impl LedgerStore {
    /// Creates the ledger in a new generation's folder.
    pub fn create(path: &Path) -> Result<(), DataError> {
        let mut connection = connect(path)?;
        let transaction = connection.transaction()?;
        transaction.execute_batch(SCHEMA)?;
        transaction.pragma_update(None, "user_version", FORMAT)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn open(path: &Path) -> Result<Self, StoreOpenError> {
        let connection = connect(path)?;
        let found: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if found != FORMAT {
            return Err(StoreOpenError::UnsupportedFormat {
                store: StoreKind::Submissions,
                found,
                expected: FORMAT,
            });
        }
        Ok(Self {
            next_due: Mutex::new(earliest(&connection)?),
            connection: Mutex::new(connection),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, DataError> {
        self.connection
            .lock()
            .map_err(|_| DataError::storage("The submission ledger is unavailable"))
    }

    pub fn preparation(&self, id: &str) -> Result<Option<String>, DataError> {
        preparation(&*self.lock()?, id)
    }

    /// Records `row` with its files in place of the preparation of the same
    /// id, in one IMMEDIATE transaction, unless `keep` takes the recorded
    /// one: then that answers and nothing changes.
    pub fn publish_preparation<T, E: From<DataError>>(
        &self,
        row: &PreparationRow,
        keep: impl FnOnce(String) -> Result<Option<T>, E>,
    ) -> Result<Option<T>, E> {
        let mut connection = self.lock()?;
        let transaction = immediate(&mut connection)?;
        if let Some(existing) = preparation(&transaction, &row.id)? {
            if let Some(kept) = keep(existing)? {
                return Ok(Some(kept));
            }
        }
        replace_preparation(&transaction, row)?;
        transaction.commit().map_err(DataError::from)?;
        Ok(None)
    }

    /// Drops a preparation; objects an operation names stay named.
    pub fn release(&self, preparation: &str) -> Result<(), DataError> {
        self.lock()?
            .execute("DELETE FROM preparations WHERE id=?1", [preparation])?;
        Ok(())
    }

    /// In one IMMEDIATE transaction: hands `make` the preparation, as it is
    /// recorded, and records the operation it makes of it with its files,
    /// unless one on the same site, user and assignment is not settled.
    /// Nothing changes when `make` refuses.
    pub fn claim<T, E: From<DataError>>(
        &self,
        preparation_id: &str,
        owner: &str,
        make: impl FnOnce(Option<String>) -> Result<Option<(OperationRow, T)>, E>,
    ) -> Result<Claimed<T>, E> {
        let mut connection = self.lock()?;
        let transaction = immediate(&mut connection)?;
        let Some((row, made)) = make(preparation(&transaction, preparation_id)?)? else {
            return Ok(Claimed::Nothing);
        };
        let unsettled = unsettled(&transaction, &row.site, row.user_id, row.assign_id)?;
        if !unsettled.is_empty() {
            return Ok(Claimed::Unsettled(made, unsettled));
        }
        insert_operation(&transaction, &row, owner)?;
        transaction.commit().map_err(DataError::from)?;
        Ok(Claimed::Recorded(made))
    }

    /// Stores `change` only while the operation's recorded state is `from`,
    /// with `refresh`, due at `now`, in the same IMMEDIATE transaction. False
    /// when something else moved the operation first.
    pub fn transition(
        &self,
        id: &str,
        from: &str,
        change: &OperationChange<'_>,
        refresh: Option<Refresh>,
        now: i64,
    ) -> Result<bool, DataError> {
        let mut connection = self.lock()?;
        let transaction = immediate(&mut connection)?;
        let changed = transaction.execute(
            "UPDATE operations SET state=?1, owner=?2, updated_at=?3, value=?4,
               next_check=CASE WHEN ?1='outcome_unknown' THEN COALESCE(next_check, ?7) ELSE NULL END
             WHERE id=?5 AND state=?6",
            params![
                change.state,
                change.owner,
                change.updated_at,
                change.value,
                id,
                from,
                change.next_check,
            ],
        )?;
        if changed == 1 {
            if let Some(refresh) = refresh {
                transaction.execute(
                    "INSERT OR REPLACE INTO refresh_outbox (operation_id, lms_course_id, revision, next_attempt)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        refresh.operation,
                        refresh.lms_course_id as i64,
                        refresh.revision as i64,
                        now
                    ],
                )?;
            }
        }
        self.commit_schedule(transaction)?;
        Ok(changed == 1)
    }

    pub fn withdraw(&self, operation: &str) -> Result<(), DataError> {
        self.lock()?.execute(
            "DELETE FROM operations WHERE id=?1 AND state='prepared'",
            [operation],
        )?;
        Ok(())
    }

    pub fn operation(&self, id: &str) -> Result<Option<String>, DataError> {
        Ok(operations(
            &*self.lock()?,
            "SELECT value FROM operations WHERE id=?1",
            params![id],
        )?
        .pop())
    }

    pub fn latest_for(&self, preparation: &str) -> Result<Option<String>, DataError> {
        Ok(operations(
            &*self.lock()?,
            "SELECT value FROM operations WHERE preparation_id=?1 ORDER BY rowid DESC LIMIT 1",
            params![preparation],
        )?
        .pop())
    }

    pub fn unsettled(
        &self,
        site: &str,
        user_id: u64,
        assign_id: u64,
    ) -> Result<Vec<String>, DataError> {
        unsettled(&*self.lock()?, site, user_id, assign_id)
    }

    /// The unsettled operations of every owner but `owner`.
    pub fn orphaned(&self, owner: &str) -> Result<Vec<String>, DataError> {
        operations(
            &*self.lock()?,
            &format!(
                "SELECT value FROM operations WHERE owner<>?1 AND state NOT IN {SETTLED} ORDER BY rowid"
            ),
            params![owner],
        )
    }

    /// The `succeeded` operations of `key`, latest first.
    pub fn succeeded(&self, key: &str) -> Result<Vec<String>, DataError> {
        operations(
            &*self.lock()?,
            "SELECT value FROM operations WHERE key=?1 AND state='succeeded' ORDER BY rowid DESC",
            params![key],
        )
    }

    /// The `outcome_unknown` operations whose next check has come, with how
    /// many checks each had.
    pub fn checks_due(&self, now: i64) -> Result<Vec<(String, u32)>, DataError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT value, checks FROM operations
             WHERE state='outcome_unknown' AND next_check IS NOT NULL AND next_check<=?1
             ORDER BY next_check",
        )?;
        let rows = statement
            .query_map([now], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// When an `outcome_unknown` operation is checked next. `queue` sets `at`
    /// only where no check is queued; otherwise `at` replaces the time and
    /// counts a check.
    pub fn schedule_check(&self, operation: &str, at: i64, queue: bool) -> Result<(), DataError> {
        let mut connection = self.lock()?;
        let transaction = immediate(&mut connection)?;
        if queue {
            transaction.execute(
                "UPDATE operations SET next_check=COALESCE(next_check, ?2)
                 WHERE id=?1 AND state='outcome_unknown'",
                params![operation, at],
            )?;
        } else {
            transaction.execute(
                "UPDATE operations SET next_check=?2, checks=checks+1
                 WHERE id=?1 AND state='outcome_unknown'",
                params![operation, at],
            )?;
        }
        self.commit_schedule(transaction)
    }

    // Recompute inside the transaction so a failed query rolls everything
    // back. Publish only after commit, still holding the writer lock.
    fn commit_schedule(&self, transaction: Transaction<'_>) -> Result<(), DataError> {
        let next = earliest(&transaction)?;
        transaction.commit()?;
        *self.next_due.guard() = next;
        Ok(())
    }

    /// When the next check or refresh is due, in Unix seconds.
    pub fn next_due(&self) -> Option<i64> {
        *self.next_due.guard()
    }

    pub fn refreshes_due(&self, now: i64) -> Result<Vec<Refresh>, DataError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT operation_id, lms_course_id, revision FROM refresh_outbox
             WHERE next_attempt<=?1 ORDER BY next_attempt",
        )?;
        let rows = statement
            .query_map([now], |row| {
                Ok(Refresh {
                    operation: row.get(0)?,
                    lms_course_id: row.get::<_, i64>(1)? as u64,
                    revision: row.get::<_, i64>(2)? as u64,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// The refresh landed, or comes again at `retry`.
    pub fn refreshed(&self, operation: &str, retry: Option<i64>) -> Result<(), DataError> {
        let mut connection = self.lock()?;
        let transaction = immediate(&mut connection)?;
        match retry {
            None => transaction.execute(
                "DELETE FROM refresh_outbox WHERE operation_id=?1",
                [operation],
            )?,
            Some(at) => transaction.execute(
                "UPDATE refresh_outbox SET next_attempt=?2 WHERE operation_id=?1",
                params![operation, at],
            )?,
        };
        self.commit_schedule(transaction)
    }

    /// Drops the preparations expired at `now` and the settled operations
    /// last written by `settled_before` (never one with a refresh to make),
    /// with their files, in one committed transaction; then answers the
    /// sha256 of every file still named.
    pub fn expire(&self, now: i64, settled_before: i64) -> Result<BTreeSet<String>, DataError> {
        let mut connection = self.lock()?;
        let transaction = immediate(&mut connection)?;
        transaction.execute("DELETE FROM preparations WHERE expires_at <= ?1", [now])?;
        transaction.execute(
            &format!(
                "DELETE FROM operations WHERE state IN {SETTLED} AND updated_at <= ?1
                 AND id NOT IN (SELECT operation_id FROM refresh_outbox)"
            ),
            [settled_before],
        )?;
        transaction.commit()?;
        let mut statement = connection.prepare(
            "SELECT sha256 FROM preparation_files UNION SELECT sha256 FROM operation_files",
        )?;
        let referenced = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<BTreeSet<_>, _>>()?;
        Ok(referenced)
    }
}

fn earliest(connection: &Connection) -> rusqlite::Result<Option<i64>> {
    connection.query_row(
        "SELECT MIN(at) FROM (
               SELECT MIN(next_check) AS at FROM operations WHERE state='outcome_unknown'
               UNION ALL SELECT MIN(next_attempt) FROM refresh_outbox)",
        [],
        |row| row.get(0),
    )
}

fn connect(path: &Path) -> Result<Connection, rusqlite::Error> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    connection.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;",
    )?;
    Ok(connection)
}

fn immediate(connection: &mut Connection) -> Result<Transaction<'_>, DataError> {
    Ok(connection.transaction_with_behavior(TransactionBehavior::Immediate)?)
}

fn replace_preparation(
    transaction: &Transaction<'_>,
    row: &PreparationRow,
) -> Result<(), DataError> {
    transaction.execute("DELETE FROM preparations WHERE id=?1", [&row.id])?;
    transaction.execute(
        "INSERT INTO preparations (id, expires_at, value) VALUES (?1, ?2, ?3)",
        params![row.id, row.expires_at, row.value],
    )?;
    insert_files(
        transaction,
        "preparation_files",
        "preparation_id",
        &row.id,
        &row.files,
    )
}

fn insert_operation(
    transaction: &Transaction<'_>,
    row: &OperationRow,
    owner: &str,
) -> Result<(), DataError> {
    transaction.execute(
        "INSERT INTO operations (id, preparation_id, site, user_id, assign_id, key, state, owner, updated_at, value)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            row.id,
            row.preparation_id,
            row.site,
            row.user_id as i64,
            row.assign_id as i64,
            row.key,
            row.state,
            owner,
            row.updated_at,
            row.value,
        ],
    )?;
    insert_files(
        transaction,
        "operation_files",
        "operation_id",
        &row.id,
        &row.files,
    )
}

fn insert_files(
    transaction: &Transaction<'_>,
    table: &str,
    column: &str,
    id: &str,
    files: &[FileRow],
) -> Result<(), DataError> {
    for file in files {
        transaction.execute(
            &format!("INSERT INTO {table} ({column}, name, sha256, bytes) VALUES (?1, ?2, ?3, ?4)"),
            params![id, file.name, file.sha256, file.bytes as i64],
        )?;
    }
    Ok(())
}

fn preparation(connection: &Connection, id: &str) -> Result<Option<String>, DataError> {
    Ok(connection
        .query_row("SELECT value FROM preparations WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .optional()?)
}

fn unsettled(
    connection: &Connection,
    site: &str,
    user_id: u64,
    assign_id: u64,
) -> Result<Vec<String>, DataError> {
    operations(
        connection,
        &format!(
            "SELECT value FROM operations WHERE site=?1 AND user_id=?2 AND assign_id=?3
                 AND state NOT IN {SETTLED} ORDER BY rowid"
        ),
        params![site, user_id as i64, assign_id as i64],
    )
}

fn operations(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<String>, DataError> {
    let mut statement = connection.prepare(sql)?;
    let values = statement
        .query_map(params, |row| row.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(values)
}

#[cfg(test)]
#[path = "../tests/ledger_store.rs"]
mod tests;
