//! The device-local record of LMS writes: what a preparation and an operation
//! are in the ledger's rows, which `app_local::store::ledger_store` keeps.
//!
//! The ledger is a file of its own. A write in flight on this device means
//! nothing on another, so backup and cloud sync never see it, and losing a
//! pending record with the school tables would lift the single-flight guard
//! and let a write whose outcome is unknown be sent again. Only one Core
//! process holds the data folder (`core.lock`), so every record whose
//! `owner` is another run lost its executor. No write transaction is held
//! across a network wait.
use super::{
    Operation, OperationState, Preparation, SnapshotFile, SubmissionError, CHECK_FIRST,
    RECEIPT_RETENTION,
};
use app_local::store::{
    ledger_store::{
        Claimed, FileRow, LedgerStore, OperationChange, OperationRow, PreparationRow, Refresh,
    },
    StoreOpenError,
};
use app_school::moodle::submission::{LmsIdentity, RemoteState};
use serde::de::DeserializeOwned;
use std::{collections::BTreeSet, path::Path};

/// How `claim` ended.
pub(super) enum Claim {
    /// The write is recorded with its snapshot references.
    Claimed(Box<Preparation>, Box<Operation>),
    /// A write for the same account and assignment is not settled yet.
    Busy(Box<Operation>),
    /// The preparation expired or is unknown.
    Expired,
}

pub(super) struct Ledger(LedgerStore);

impl Ledger {
    pub(super) fn open(path: &Path) -> Result<Self, SubmissionError> {
        LedgerStore::open(path)
            .map(Self)
            .map_err(|error| match error {
                StoreOpenError::UnsupportedFormat {
                    found, expected, ..
                } => SubmissionError::UnsupportedLedger { found, expected },
                StoreOpenError::Io(message) => SubmissionError::Storage(message),
                error => SubmissionError::Storage(error.to_string()),
            })
    }

    pub(super) fn preparation(&self, id: &str) -> Result<Option<Preparation>, SubmissionError> {
        self.0
            .preparation(id)?
            .map(|value| decode(&value))
            .transpose()
    }

    /// Records `preparation` with its snapshot references, in one
    /// transaction, unless the same preparation is recorded and unexpired:
    /// then that one answers. Runs under the snapshots' publication lock.
    pub(super) fn publish_preparation(
        &self,
        preparation: &Preparation,
        now: i64,
    ) -> Result<Preparation, SubmissionError> {
        let row = PreparationRow {
            id: preparation.id.clone(),
            expires_at: preparation.expires_at,
            value: serde_json::to_string(preparation)?,
            files: file_rows(&preparation.files),
        };
        let kept = self.0.publish_preparation(&row, |existing| {
            let existing: Preparation = decode(&existing)?;
            Ok::<_, SubmissionError>((existing.expires_at > now).then_some(existing))
        })?;
        Ok(kept.unwrap_or_else(|| preparation.clone()))
    }

    /// Drops a preparation whose write succeeded; its objects stay while
    /// the operation names them.
    pub(super) fn release(&self, preparation: &str) -> Result<(), SubmissionError> {
        Ok(self.0.release(preparation)?)
    }

    /// In one transaction: reads the preparation, checks it has not expired
    /// and that `check` accepts it, refuses while a write for its account and
    /// assignment is not settled, and records the write `operation` makes of
    /// it with its snapshot references. Once it commits, the preparation's
    /// expiry no longer matters.
    pub(super) fn claim(
        &self,
        preparation_id: &str,
        now: i64,
        owner: &str,
        check: impl FnOnce(&Preparation) -> Result<(), SubmissionError>,
        operation: impl FnOnce(&Preparation) -> Operation,
    ) -> Result<Claim, SubmissionError> {
        let claimed = self.0.claim(preparation_id, owner, |recorded| {
            let recorded = recorded
                .map(|value| decode::<Preparation>(&value))
                .transpose()?;
            let Some(preparation) = recorded.filter(|found| found.expires_at > now) else {
                return Ok(None);
            };
            check(&preparation)?;
            let operation = operation(&preparation);
            let row = operation_row(&operation)?;
            Ok::<_, SubmissionError>(Some((row, (preparation, operation))))
        })?;
        Ok(match claimed {
            Claimed::Recorded((preparation, operation)) => {
                Claim::Claimed(Box::new(preparation), Box::new(operation))
            }
            Claimed::Unsettled((_, operation), unsettled) => {
                let mut busy: Vec<Operation> = decode_all(&unsettled)?;
                // The same write, when it is among them, answers for itself.
                let same = busy.iter().position(|other| other.key == operation.key);
                Claim::Busy(Box::new(busy.swap_remove(same.unwrap_or(0))))
            }
            Claimed::Nothing => Claim::Expired,
        })
    }

    /// Stores `operation` as it is now, owned by `owner`, only while its
    /// recorded state is `from`. False when something else moved it first:
    /// a cancel or recovery. A settled state commits with `refresh`, the
    /// assignment to read again, in the same transaction.
    pub(super) fn transition(
        &self,
        operation: &Operation,
        from: OperationState,
        owner: &str,
        refresh: Option<Refresh>,
        now: i64,
    ) -> Result<bool, SubmissionError> {
        let change = OperationChange {
            state: operation.state.name(),
            owner,
            updated_at: operation.updated_at,
            value: &serde_json::to_string(operation)?,
            next_check: operation.updated_at + CHECK_FIRST,
        };
        Ok(self
            .0
            .transition(&operation.id, from.name(), &change, refresh, now)?)
    }

    /// Forgets a claimed write that was refused before anything was sent.
    pub(super) fn withdraw(&self, operation: &str) -> Result<(), SubmissionError> {
        Ok(self.0.withdraw(operation)?)
    }

    pub(super) fn operation(&self, id: &str) -> Result<Option<Operation>, SubmissionError> {
        self.0
            .operation(id)?
            .map(|value| decode(&value))
            .transpose()
    }

    /// The latest write of `preparation`.
    pub(super) fn latest_for(
        &self,
        preparation: &str,
    ) -> Result<Option<Operation>, SubmissionError> {
        self.0
            .latest_for(preparation)?
            .map(|value| decode(&value))
            .transpose()
    }

    /// The write not settled yet for one account and assignment.
    pub(super) fn unsettled(
        &self,
        identity: &LmsIdentity,
        assign_id: u64,
    ) -> Result<Vec<Operation>, SubmissionError> {
        decode_all(
            &self
                .0
                .unsettled(&identity.site, identity.user_id, assign_id)?,
        )
    }

    /// Unsettled writes another run owned: their executor is gone.
    pub(super) fn orphaned(&self, owner: &str) -> Result<Vec<Operation>, SubmissionError> {
        decode_all(&self.0.orphaned(owner)?)
    }

    /// A write of the same content Core confirmed, while the LMS still
    /// holds exactly what it found then.
    pub(super) fn receipt(
        &self,
        key: &str,
        state: &RemoteState,
    ) -> Result<Option<Operation>, SubmissionError> {
        Ok(decode_all::<Operation>(&self.0.succeeded(key)?)?
            .into_iter()
            .find(|operation| operation.verified.as_ref() == Some(state)))
    }

    /// Writes whose outcome is unknown and whose next check has come, with
    /// how many checks each had.
    pub(super) fn checks_due(&self, now: i64) -> Result<Vec<(Operation, u32)>, SubmissionError> {
        self.0
            .checks_due(now)?
            .into_iter()
            .map(|(value, checks)| Ok((decode(&value)?, checks)))
            .collect()
    }

    /// When an unknown write is read next. `queue` sets `at` only where no
    /// check is queued; otherwise `at` replaces the time and counts a check.
    pub(super) fn schedule_check(
        &self,
        operation: &str,
        at: i64,
        queue: bool,
    ) -> Result<(), SubmissionError> {
        Ok(self.0.schedule_check(operation, at, queue)?)
    }

    /// When the next check or refresh is due, in Unix seconds.
    pub(super) fn next_due(&self) -> Result<Option<i64>, SubmissionError> {
        Ok(self.0.next_due()?)
    }

    pub(super) fn refreshes_due(&self, now: i64) -> Result<Vec<Refresh>, SubmissionError> {
        Ok(self.0.refreshes_due(now)?)
    }

    /// The refresh landed, or comes again at `retry`.
    pub(super) fn refreshed(
        &self,
        operation: &str,
        retry: Option<i64>,
    ) -> Result<(), SubmissionError> {
        Ok(self.0.refreshed(operation, retry)?)
    }

    /// Maintenance, first half: drops expired preparations and settled
    /// writes past their retention (never one with a refresh to make), with
    /// their references, in one committed transaction; then answers every
    /// object still referenced.
    pub(super) fn expire(&self, now: i64) -> Result<BTreeSet<String>, SubmissionError> {
        Ok(self.0.expire(now, now - RECEIPT_RETENTION)?)
    }
}

fn operation_row(operation: &Operation) -> Result<OperationRow, SubmissionError> {
    Ok(OperationRow {
        id: operation.id.clone(),
        preparation_id: operation.preparation_id.clone(),
        site: operation.identity.site.clone(),
        user_id: operation.identity.user_id,
        assign_id: operation.assign_id,
        key: operation.key.clone(),
        state: operation.state.name(),
        updated_at: operation.updated_at,
        value: serde_json::to_string(operation)?,
        files: file_rows(&operation.files),
    })
}

fn file_rows(files: &[SnapshotFile]) -> Vec<FileRow> {
    files
        .iter()
        .map(|file| FileRow {
            name: file.name.clone(),
            sha256: file.sha256.clone(),
            bytes: file.bytes,
        })
        .collect()
}

fn decode<T: DeserializeOwned>(value: &str) -> Result<T, SubmissionError> {
    Ok(serde_json::from_str(value)?)
}

fn decode_all<T: DeserializeOwned>(values: &[String]) -> Result<Vec<T>, SubmissionError> {
    values.iter().map(|value| decode(value)).collect()
}
