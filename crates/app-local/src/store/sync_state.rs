//! Freshness per (dataset, key): the one record of whether a piece of school
//! or reference data is current, kept like a keyspace (`d/azfvr2`).
//!
//! A key is the atomic unit of a sync. Its rows and its `dataset_state` row
//! commit in one transaction ([`commit`]), so nothing is marked fresh unless
//! all of it landed. A failed or cancelled read writes no rows; [`fail`] only
//! pushes that key's next attempt back.
//!
//! Besides when it was read, each key holds when its content last changed
//! (`changed_at`) and a sorted set of times it falls due because something
//! else changed (`due_marks`, [`mark_due`]). Every read ends in
//! [`record_run`], in the transaction that wrote its rows: a read that
//! landed clears the marks it answers (set before it started), and one that
//! changed rows stamps `changed_at` and marks what depends on the key
//! ([`dependents`]). Ingest only says whether its key changed; the planner
//! only reads these facts. `sync_runs` is diagnostics.
use crate::store::DataError;
use app_rules::freshness::{backoff, Dataset, Key, KeyState, Outcome, RunOutcome};
use app_rules::freshness::{dependents, failure::ReadFailure, reference};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};

/// A complete read of one key.
pub struct Commit<'a> {
    /// ETag, content hash or index hash, when the source offers one.
    pub validator: Option<&'a str>,
    pub outcome: Outcome,
    /// Short reason shown for `Unavailable`; never response text.
    pub message: Option<&'a str>,
}

/// Marks `key` fresh. Call inside the transaction that wrote the key's rows.
pub fn commit(
    connection: &Connection,
    key: &Key,
    commit: Commit<'_>,
    now: DateTime<Utc>,
) -> Result<(), DataError> {
    connection
        .execute(
            "INSERT INTO dataset_state(dataset,key,fetched_at,validator,outcome,message,failures)
             VALUES(?1,?2,?3,?4,?5,?6,0)
             ON CONFLICT(dataset,key) DO UPDATE SET
               fetched_at=excluded.fetched_at, validator=excluded.validator,
               outcome=excluded.outcome, message=excluded.message,
               failures=0, next_eligible=NULL, last_error=NULL",
            params![
                key.dataset.name(),
                key.key,
                now.to_rfc3339(),
                commit.validator,
                commit.outcome.as_str(),
                commit.message,
            ],
        )
        .map_err(DataError::from)?;
    Ok(())
}

/// The source reported no change (304, same hash): renew `fetched_at` only.
/// Returns false, and changes nothing, when the key has no stored content;
/// the caller must then read the content in full.
pub fn renew(connection: &Connection, key: &Key, now: DateTime<Utc>) -> Result<bool, DataError> {
    let renewed = connection
        .execute(
            "UPDATE dataset_state SET fetched_at=?3, failures=0, next_eligible=NULL, last_error=NULL
             WHERE dataset=?1 AND key=?2 AND fetched_at IS NOT NULL",
            params![key.dataset.name(), key.key, now.to_rfc3339()],
        )
        .map_err(DataError::from)?;
    Ok(renewed > 0)
}

/// Records a failed read and returns when the key may be tried again.
/// Stored rows and `fetched_at` stay. A site out of reach never lengthens the
/// wait: the host's breaker spaces the tries, and a network that came back
/// ends its pause (`d/kt8ts2`), not a key's.
pub fn fail(
    connection: &Connection,
    key: &Key,
    error_kind: &ReadFailure,
    now: DateTime<Utc>,
) -> Result<DateTime<Utc>, DataError> {
    let failures: u32 = connection
        .query_row(
            "SELECT failures FROM dataset_state WHERE dataset=?1 AND key=?2",
            params![key.dataset.name(), key.key],
            |row| row.get(0),
        )
        .optional()
        .map_err(DataError::from)?
        .unwrap_or(0);
    let failures = if error_kind.unreached() {
        1
    } else {
        failures.saturating_add(1)
    };
    let next = now + backoff(failures);
    connection
        .execute(
            "INSERT INTO dataset_state(dataset,key,failures,next_eligible,last_error)
             VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(dataset,key) DO UPDATE SET
               failures=excluded.failures, next_eligible=excluded.next_eligible,
               last_error=excluded.last_error",
            params![
                key.dataset.name(),
                key.key,
                failures,
                next.to_rfc3339(),
                error_kind.to_string(),
            ],
        )
        .map_err(DataError::from)?;
    Ok(next)
}

/// Forgets that `key` was fetched, so it reads as missing: call in the
/// transaction that deletes its content (gc), so no validator or freeze can
/// keep the gap.
pub fn invalidate(connection: &Connection, key: &Key) -> Result<(), DataError> {
    connection
        .execute(
            "UPDATE dataset_state SET fetched_at=NULL, validator=NULL, outcome=NULL
             WHERE dataset=?1 AND key=?2",
            params![key.dataset.name(), key.key],
        )
        .map_err(DataError::from)?;
    Ok(())
}

/// Notes that the interface read these keys, for gc.
pub fn touch(connection: &Connection, keys: &[Key], now: DateTime<Utc>) -> Result<(), DataError> {
    let mut statement = connection
        .prepare_cached("UPDATE dataset_state SET last_used=?3 WHERE dataset=?1 AND key=?2")
        .map_err(DataError::from)?;
    let now = now.to_rfc3339();
    for key in keys {
        statement
            .execute(params![key.dataset.name(), key.key, now])
            .map_err(DataError::from)?;
    }
    Ok(())
}

const COLUMNS: &str = "dataset,key,fetched_at,validator,outcome,message,
    failures,next_eligible,last_error,last_used,changed_at,due_marks";

fn time(value: Option<String>) -> Option<DateTime<Utc>> {
    value
        .and_then(|value| DateTime::parse_from_rfc3339(&value).ok())
        .map(|value| value.with_timezone(&Utc))
}

fn key_state(row: &rusqlite::Row<'_>) -> rusqlite::Result<KeyState> {
    Ok(KeyState {
        dataset: row.get(0)?,
        key: row.get(1)?,
        fetched_at: time(row.get(2)?),
        validator: row.get(3)?,
        outcome: match row.get::<_, Option<String>>(4)?.as_deref() {
            Some("complete") => Some(Outcome::Complete),
            Some("unavailable") => Some(Outcome::Unavailable),
            _ => None,
        },
        message: row.get(5)?,
        failures: row.get(6)?,
        next_eligible: time(row.get(7)?),
        last_error: row
            .get::<_, Option<String>>(8)?
            .map(|name| ReadFailure::from_stored(&name)),
        last_used: time(row.get(9)?),
        changed_at: time(row.get(10)?),
        due_marks: marks(row.get::<_, Option<String>>(11)?.as_deref()).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                11,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
    })
}

/// The stored set of due marks, earliest first. A value `store_marks` did
/// not write fails the read.
fn marks(raw: Option<&str>) -> Result<Vec<DateTime<Utc>>, DataError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let corrupt = |error: &dyn std::fmt::Display| {
        DataError::Storage(format!("corrupt due_marks {raw:?}: {error}"))
    };
    let mut marks = serde_json::from_str::<Vec<String>>(raw)
        .map_err(|error| corrupt(&error))?
        .iter()
        .map(|at| {
            DateTime::parse_from_rfc3339(at)
                .map(|at| at.with_timezone(&Utc))
                .map_err(|error| corrupt(&error))
        })
        .collect::<Result<Vec<_>, _>>()?;
    marks.sort();
    marks.dedup();
    Ok(marks)
}

fn store_marks(
    connection: &Connection,
    key: &Key,
    marks: &[DateTime<Utc>],
) -> Result<(), DataError> {
    let raw = (!marks.is_empty()).then(|| {
        serde_json::Value::from(marks.iter().map(|at| at.to_rfc3339()).collect::<Vec<_>>())
            .to_string()
    });
    connection
        .execute(
            "INSERT INTO dataset_state(dataset,key,due_marks) VALUES(?1,?2,?3)
             ON CONFLICT(dataset,key) DO UPDATE SET due_marks=excluded.due_marks",
            params![key.dataset.name(), key.key, raw],
        )
        .map_err(DataError::from)?;
    Ok(())
}

fn stored_marks(connection: &Connection, key: &Key) -> Result<Vec<DateTime<Utc>>, DataError> {
    let raw: Option<Option<String>> = connection
        .query_row(
            "SELECT due_marks FROM dataset_state WHERE dataset=?1 AND key=?2",
            params![key.dataset.name(), key.key],
            |row| row.get(0),
        )
        .optional()
        .map_err(DataError::from)?;
    marks(raw.flatten().as_deref())
}

/// Makes `key` due at `at`, beside any marks it already has: like `ZADD`,
/// the set keeps every distinct time until a read answers it.
pub(crate) fn mark_due(
    connection: &Connection,
    key: &Key,
    at: DateTime<Utc>,
) -> Result<(), DataError> {
    let mut marks = stored_marks(connection, key)?;
    if !marks.contains(&at) {
        marks.push(at);
        marks.sort();
    }
    store_marks(connection, key, &marks)
}

/// The keyspace side of a read that landed: the marks set before it
/// started are answered; a read that changed rows stamps `changed_at` and
/// marks the key's dependents.
fn settle_read(connection: &Connection, run: &RunRecord<'_>) -> Result<(), DataError> {
    let left: Vec<DateTime<Utc>> = stored_marks(connection, run.key)?
        .into_iter()
        .filter(|at| *at > run.started_at)
        .collect();
    store_marks(connection, run.key, &left)?;
    if run.changed > 0 {
        connection
            .execute(
                "UPDATE dataset_state SET changed_at=?3 WHERE dataset=?1 AND key=?2",
                params![
                    run.key.dataset.name(),
                    run.key.key,
                    run.finished_at.to_rfc3339()
                ],
            )
            .map_err(DataError::from)?;
        for (dependent, after) in dependents(run.key) {
            mark_due(connection, &dependent, run.finished_at + after)?;
        }
    }
    Ok(())
}

pub fn get(connection: &Connection, key: &Key) -> Result<Option<KeyState>, DataError> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM dataset_state WHERE dataset=?1 AND key=?2"),
            params![key.dataset.name(), key.key],
            key_state,
        )
        .optional()
        .map_err(DataError::from)
}

/// Every key of `dataset`, or of all datasets.
pub fn list(connection: &Connection, dataset: Option<Dataset>) -> Result<Vec<KeyState>, DataError> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT {COLUMNS} FROM dataset_state WHERE ?1 IS NULL OR dataset=?1 ORDER BY dataset,key"
        ))
        .map_err(DataError::from)?;
    let rows = statement
        .query_map([dataset.map(Dataset::name)], key_state)
        .map_err(DataError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(DataError::from)?;
    Ok(rows)
}

pub struct RunRecord<'a> {
    /// Correlates the rows of one pull (the pull job id).
    pub run: &'a str,
    pub key: &'a Key,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub outcome: RunOutcome,
    pub changed: usize,
    pub requests: Option<u32>,
    pub bytes: Option<u64>,
    /// Canonical source: a REST function name, `host/path` for a page
    /// ([`source_of_url`]), or an Isct-Data file URL. Never a query string.
    pub source: &'a str,
    pub error_kind: Option<&'a ReadFailure>,
}

/// Ends one read: its diagnostics row, and for a read that landed
/// ([`RunOutcome::lands`]) its keyspace side (`settle_read`). Call in the
/// transaction that wrote the read's rows.
pub fn record_run(connection: &Connection, run: &RunRecord<'_>) -> Result<(), DataError> {
    if run.outcome.lands() {
        settle_read(connection, run)?;
    }
    let source = if run.key.dataset == Dataset::Reference {
        reference::visible_url(run.source)
    } else {
        run.source
    };
    connection
        .execute(
            "INSERT INTO sync_runs(run,dataset,key,started_at,finished_at,outcome,changed,requests,bytes,source,error_kind)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                run.run,
                run.key.dataset.name(),
                run.key.key,
                run.started_at.to_rfc3339(),
                run.finished_at.to_rfc3339(),
                run.outcome.as_str(),
                run.changed as i64,
                run.requests,
                run.bytes.map(|bytes| bytes as i64),
                source,
                run.error_kind.map(ToString::to_string),
            ],
        )
        .map_err(DataError::from)?;
    Ok(())
}

/// The `sync_runs` dataset of the passes that clear unused content: they read
/// no key.
const GC_RUN: &str = "gc";

/// When the last clearing of unused content finished, as stored.
pub fn last_gc(connection: &Connection) -> Result<Option<String>, DataError> {
    connection
        .query_row(
            "SELECT MAX(finished_at) FROM sync_runs WHERE dataset=?1",
            [GC_RUN],
            |row| row.get(0),
        )
        .map_err(DataError::from)
}

/// Records a clearing of unused content that changed `changed` rows. Call in
/// the transaction that cleared it.
pub fn record_gc(
    connection: &Connection,
    now: DateTime<Utc>,
    changed: usize,
) -> Result<(), DataError> {
    connection
        .execute(
            "INSERT INTO sync_runs(run,dataset,key,started_at,finished_at,outcome,changed,source)
             VALUES(?1,?2,'all',?3,?3,'complete',?4,'sync_gc')",
            params![
                uuid::Uuid::now_v7().simple().to_string(),
                GC_RUN,
                now.to_rfc3339(),
                changed as i64,
            ],
        )
        .map_err(DataError::from)?;
    Ok(())
}

/// Deletes the diagnostics of runs that finished before `before`. Returns how
/// many went.
pub fn drop_runs(connection: &Connection, before: DateTime<Utc>) -> Result<usize, DataError> {
    connection
        .execute(
            "DELETE FROM sync_runs WHERE finished_at < ?1",
            [before.to_rfc3339()],
        )
        .map_err(DataError::from)
}

#[cfg(test)]
#[path = "../tests/sync_state.rs"]
mod tests;
