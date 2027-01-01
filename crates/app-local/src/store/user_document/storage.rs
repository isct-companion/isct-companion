//! The writer keeps one document. Readers rebuild their own SQLite snapshot.
use super::*;
use automerge::ReadDoc;
use std::sync::Mutex;

const MAX_CHANGES: i64 = 128;
const MAX_BYTES: i64 = 256 * 1024;
const CACHE_OPS: u64 = 50_000;
const CACHE_BYTES: i64 = 2 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Cache(Mutex<Option<AutoCommit>>);

pub(crate) fn info(connection: &Connection) -> Result<(String, i64), DataError> {
    Ok(connection.query_row(
        "SELECT version,latest_ms FROM user_changes ORDER BY seq DESC LIMIT 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?)
}

pub(super) fn initialize(tx: &Transaction<'_>) -> Result<(), DataError> {
    if !tx
        .query_row("SELECT EXISTS(SELECT 1 FROM user_changes)", [], |row| row.get::<_, bool>(0))?
    {
        let bytes: Vec<u8> =
            tx.query_row("SELECT data FROM user_document", [], |row| row.get(0))?;
        let mut doc = document::load(&bytes)?;
        let latest = doc
            .get_changes_meta(&[])
            .iter()
            .map(|c| c.timestamp)
            .max()
            .unwrap_or(0);
        checkpoint(tx, &document::version(&mut doc), latest)?;
    }
    Ok(())
}

fn checkpoint(tx: &Transaction<'_>, version: &str, latest: i64) -> Result<(), DataError> {
    tx.execute(
        "INSERT INTO user_changes VALUES (0,?1,x'',?2)",
        rusqlite::params![version, latest],
    )?;
    Ok(())
}

impl Cache {
    /// A rollback, import or another writer can leave the cached heads behind.
    pub(crate) fn take(&self, tx: &Transaction<'_>) -> Result<AutoCommit, DataError> {
        let held = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(mut doc) = held {
            if info(tx)?.0 == document::version(&mut doc) {
                return Ok(doc);
            }
        }
        load(tx)
    }

    pub(crate) fn write(
        &self,
        tx: &Transaction<'_>,
        mut doc: AutoCommit,
        edits: Vec<(String, Value)>,
        device: &str,
    ) -> Result<(), DataError> {
        super::write(tx, &mut doc, edits, (device, Origin::Edit))?;
        self.keep(tx, doc)
    }

    pub(crate) fn keep(&self, tx: &Transaction<'_>, doc: AutoCommit) -> Result<(), DataError> {
        if doc.stats().num_ops <= CACHE_OPS
            && tx.query_row("SELECT length(data) FROM user_document", [], |row| {
                row.get::<_, i64>(0)
            })? <= CACHE_BYTES
        {
            *self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(doc);
        }
        Ok(())
    }
}

pub(crate) fn load(connection: &Connection) -> Result<AutoCommit, DataError> {
    let bytes: Vec<u8> =
        connection.query_row("SELECT data FROM user_document", [], |row| row.get(0))?;
    let mut doc = document::load(&bytes)?;
    drop(bytes);
    let mut deltas = Vec::new();
    let mut statement =
        connection.prepare("SELECT data FROM user_changes WHERE seq>0 ORDER BY seq")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        deltas.extend_from_slice(
            row.get_ref(0)?
                .as_blob()
                .map_err(|_| DataError::storage("invalid user change"))?,
        );
    }
    if !deltas.is_empty() {
        doc.load_incremental(&deltas)
            .map_err(app_rules::error::RuleError::from)?;
        document::check_format(&doc)?;
    }
    if info(connection)?.0 != document::version(&mut doc) {
        return Err(DataError::storage("incomplete user document changes"));
    }
    Ok(doc)
}

/// Sequence zero identifies the checkpoint even when the tail is empty.
pub(super) fn persist(
    tx: &Transaction<'_>,
    doc: &mut AutoCommit,
    before: &[ChangeHash],
) -> Result<(), DataError> {
    let (seq, len): (i64, i64) = tx.query_row(
        "SELECT coalesce(max(seq),0),coalesce(sum(length(data)),0) FROM user_changes",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let version = document::version(doc);
    let latest = doc
        .get_changes_meta(before)
        .iter()
        .fold(info(tx)?.1, |ms, c| ms.max(c.timestamp));
    let delta = doc.save_after(before);
    if seq + 1 >= MAX_CHANGES || len + delta.len() as i64 >= MAX_BYTES {
        drop(delta);
        tx.execute("UPDATE user_document SET data=?1", [doc.save()])?;
        tx.execute("DELETE FROM user_changes", [])?;
        checkpoint(tx, &version, latest)?;
    } else {
        tx.execute(
            "INSERT INTO user_changes VALUES (?1,?2,?3,?4)",
            rusqlite::params![seq + 1, version, delta, latest],
        )?;
    }
    Ok(())
}
