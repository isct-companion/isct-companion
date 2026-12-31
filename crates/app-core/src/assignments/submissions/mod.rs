//! LMS writes of assignment submissions, with uniqueness, idempotency and
//! recovery owned by Core, never by the caller
//! (`approach/lms-submission-contract`).
//!
//! A write takes two steps. `prepare` reads what the LMS holds now,
//! snapshots `submit/` by name, size and sha256 (`snapshots`) and returns an
//! immutable [`Preparation`], published with its snapshot in one ledger
//! transaction; the same content against the same LMS state gives the same
//! preparation. `execute` takes the preparation's id with an echo of its
//! summary, the one the MCP client showed the person, and refuses any
//! difference; in one transaction it checks the preparation has not expired
//! and records the write with its snapshot. It reads the LMS again under
//! the account permit it then holds through the upload and the save,
//! refuses when the account, its generation or what the LMS holds moved,
//! and uploads only the snapshot. Core derives the idempotency key itself;
//! anything a caller passes is only a handle. One write per account and
//! assignment runs at a time, its stage is stored before anything is sent,
//! and a write whose outcome is unknown is settled by reading the LMS, never
//! by sending it again.
//!
//! Every LMS read here (preparation, preflight, verification) is a
//! `PlanEngine` read: the engine's holds, lanes and ownership apply, and a
//! verification is never joined with a read from before the write. A write
//! counts as applied only on evidence bound to the account, the attempt and
//! the content: the files the LMS holds are downloaded and their sha256
//! compared. Names and sizes alone are inconclusive, and so is time: an
//! unknown outcome keeps blocking new writes, read less and less often,
//! until the LMS shows one. A settled write commits with the assignment to
//! read again (`refresh_outbox`), which the engine reads past any refresh
//! that started before the write.
//!
//! Nothing can lock the LMS against a browser or another device; checking
//! the baseline again narrows that window and cannot close it.
mod checks;
mod error;
mod ledger;
mod operation;
mod preparation;
mod snapshots;
mod writing;

pub(crate) use error::{SubmissionError, Unsupported};
pub(crate) use operation::{OperationState, SubmissionAction, SubmissionOperation};
pub(crate) use preparation::{Preparation, SubmissionSummary};

use super::workspaces::AssignmentWorkspaces;
use app_infra::tasks::RuntimeTasks;
use app_jobs::sync::PlanHints;
use app_local::store::{
    self,
    ledger_store::{self, LedgerStore},
    root, DataStore, StoreKind,
};
use app_rules::error::{Coded, CoreFailure, ErrorCode};
use app_school::moodle::submission::{
    LmsModule, RemoteSubmission, SubmissionTransport, TransportError, WriteGrant, WritePermit,
};
use ledger::{Claim, Ledger};
use operation::{Operation, Verdict};
use preparation::{confirm, reversibility, supported, within_limits, PREPARATION_TTL};
use serde::{Deserialize, Serialize};
use snapshots::Snapshots;
use std::sync::Arc;

/// The service as opened with Core, or why it could not open (a ledger
/// another build wrote, an unreadable data folder): then writes are off and
/// reads untouched.
pub(crate) type Submissions = Arc<Result<SubmissionService, CoreFailure>>;

/// Settled writes stay as receipts only while their preparation could still
/// be executed, so a repeated execute finds the write it repeats; the ledger
/// keeps no history beyond that.
const RECEIPT_RETENTION: i64 = PREPARATION_TTL;

/// `execute`'s input: a handle and the summary the client confirmed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExecuteRequest {
    pub(crate) preparation_id: String,
    pub(crate) summary: SubmissionSummary,
}

type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// Prepares, executes and settles LMS writes for every shell and the MCP
/// tools.
#[derive(Clone)]
pub(crate) struct SubmissionService {
    store: DataStore,
    workspaces: AssignmentWorkspaces,
    transport: Arc<dyn SubmissionTransport>,
    /// What this service alone holds, so only it can write.
    grant: Arc<WriteGrant>,
    ledger: Arc<Ledger>,
    snapshots: Arc<Snapshots>,
    /// The engine every read goes through. Weak: the engine owns this
    /// service's duty.
    plan: PlanHints,
    /// Core's owned tasks: a claimed write runs to its end in them, past a
    /// caller that stopped waiting, and shutdown drains it.
    tasks: RuntimeTasks,
    /// This run, the owner of every write it starts.
    owner: String,
    now: Clock,
}

impl SubmissionService {
    /// Opens the ledger's active generation, or builds a new, empty one for
    /// a folder without one. Another format is refused and kept. Then
    /// recovers what earlier runs left unsettled.
    pub(crate) fn open(
        store: &DataStore,
        workspaces: AssignmentWorkspaces,
        transport: Arc<dyn SubmissionTransport>,
        grant: WriteGrant,
        plan: PlanHints,
        tasks: RuntimeTasks,
    ) -> Result<Self, SubmissionError> {
        Self::with_clock(
            store,
            workspaces,
            transport,
            grant,
            plan,
            tasks,
            Arc::new(|| app_infra::clock::now().timestamp()),
        )
    }

    fn with_clock(
        store: &DataStore,
        workspaces: AssignmentWorkspaces,
        transport: Arc<dyn SubmissionTransport>,
        grant: WriteGrant,
        plan: PlanHints,
        tasks: RuntimeTasks,
        now: Clock,
    ) -> Result<Self, SubmissionError> {
        let root = store.root();
        let active = root
            .active(StoreKind::Submissions)
            .map_err(|error| SubmissionError::Storage(error.to_string()))?;
        let generation = match active {
            Some(active) if active.format == ledger_store::FORMAT => {
                root.paths().generation(StoreKind::Submissions, &active.id)
            }
            Some(active) => {
                return Err(SubmissionError::UnsupportedLedger {
                    found: active.format,
                    expected: ledger_store::FORMAT,
                })
            }
            None => {
                let (id, directory) = root
                    .new_generation(StoreKind::Submissions)
                    .map_err(|error| SubmissionError::Storage(error.to_string()))?;
                let built = LedgerStore::create(&directory.join(ledger_store::FILE))
                    .map_err(SubmissionError::from)
                    .and_then(|()| Snapshots::open(&directory, root.clone()).map(|_| ()))
                    .map_err(|error| store::StoreOpenError::Io(error.to_string()));
                root::finish_candidate(&directory, built)
                    .and_then(|()| {
                        root.publish(&[root::Candidate {
                            kind: StoreKind::Submissions,
                            generation: root::Generation { id, format: ledger_store::FORMAT },
                        }])
                    })
                    .map_err(|error| SubmissionError::Storage(error.to_string()))?;
                directory
            }
        };
        let service = Self {
            store: store.clone(),
            workspaces,
            transport,
            grant: Arc::new(grant),
            ledger: Arc::new(Ledger::open(&generation.join(ledger_store::FILE))?),
            snapshots: Arc::new(Snapshots::open(&generation, root.clone())?),
            plan,
            tasks,
            owner: root.boot().to_owned(),
            now,
        };
        service.recover()?;
        Ok(service)
    }

    fn now(&self) -> i64 {
        (self.now)()
    }

    /// Every LMS write today comes from an agent, so the person's switch
    /// gates the write path itself, not only the tool that asks for it. It
    /// is read again before each request that changes the LMS.
    fn allowed(&self) -> Result<(), SubmissionError> {
        if self.store.lms_writes_enabled()? {
            Ok(())
        } else {
            Err(SubmissionError::WritesDisabled)
        }
    }

    /// Settles what earlier runs left unsettled; their executor is gone
    /// (only one Core holds the data folder). A write that never sent its
    /// save or removal failed; one that may have is read until the LMS
    /// shows what it did.
    fn recover(&self) -> Result<(), SubmissionError> {
        for mut operation in self.ledger.orphaned(&self.owner)? {
            let from = operation.state;
            match from {
                OperationState::Prepared | OperationState::Uploading => {
                    operation.failure = Some(ErrorCode::Stopped);
                    self.advance(&mut operation, OperationState::Failed, from)?;
                }
                OperationState::Saving | OperationState::Verifying => {
                    self.advance(&mut operation, OperationState::OutcomeUnknown, from)?;
                }
                // Read on its schedule, now owned by this run.
                OperationState::OutcomeUnknown => {
                    self.advance(&mut operation, OperationState::OutcomeUnknown, from)?;
                }
                OperationState::Succeeded | OperationState::Failed => {}
            }
        }
        Ok(())
    }

    /// Maintenance: expired preparations, receipts past their retention and
    /// the snapshot objects nothing names any more go.
    pub(crate) fn maintain(&self, now: i64) -> Result<(), SubmissionError> {
        let ledger = self.ledger.clone();
        let removed = self.snapshots.collect(move || ledger.expire(now))?;
        if removed > 0 {
            log::info!(target: "app_core::submissions", "{removed} snapshot objects collected");
        }
        Ok(())
    }

    /// Executes a preparation whose summary the client confirmed. The same
    /// write again, however it is asked for, answers with the operation it
    /// already is; a write is sent at most once per execution, and only the
    /// snapshot is uploaded.
    pub(crate) async fn execute(
        &self,
        request: ExecuteRequest,
    ) -> Result<SubmissionOperation, SubmissionError> {
        self.allowed()?;
        let now = self.now();
        let Some(prepared) = self
            .ledger
            .preparation(&request.preparation_id)?
            .filter(|preparation| preparation.expires_at > now)
        else {
            return self.repeated(&request.preparation_id);
        };
        confirm(&prepared.summary(), &request.summary)?;
        if prepared.action == SubmissionAction::Save {
            self.check_files(&prepared).await?;
        }
        let claimed =
            self.ledger
                .claim(&request.preparation_id, now, &self.owner, |preparation| {
                    confirm(&preparation.summary(), &request.summary)
                })?;
        let (preparation, operation) = match claimed {
            Claim::Claimed(preparation, operation) => (*preparation, *operation),
            Claim::Busy(existing) if existing.key == Operation::new(&prepared, now).key => {
                return Ok(existing.public());
            }
            Claim::Busy(existing) => return Err(refusal(&existing)),
            Claim::Expired => return self.repeated(&request.preparation_id),
        };
        // Core owns a claimed write to its end: a caller that stops waiting
        // does not stop it, and shutdown waits for it.
        let service = self.clone();
        self.tasks
            .run(async move { service.run(preparation, operation).await })
            .await
            .map_err(|_| SubmissionError::Storage("The submission task stopped".into()))?
    }

    /// A preparation is dropped once its write succeeded; repeating it
    /// answers with that write.
    fn repeated(&self, preparation: &str) -> Result<SubmissionOperation, SubmissionError> {
        match self.ledger.latest_for(preparation)? {
            Some(operation) if operation.state != OperationState::Failed => {
                self.ensure_checked(&operation)?;
                Ok(operation.public())
            }
            _ => Err(SubmissionError::Expired),
        }
    }

    /// One write's state as the ledger has it; an unknown one is read on
    /// its schedule (queued now if it had none). Never reads the LMS itself.
    pub(crate) fn status(&self, operation: &str) -> Result<SubmissionOperation, SubmissionError> {
        let operation = self.known(operation)?;
        self.ensure_checked(&operation)?;
        Ok(operation.public())
    }

    fn known(&self, operation: &str) -> Result<Operation, SubmissionError> {
        self.ledger
            .operation(operation)?
            .ok_or_else(|| SubmissionError::Input("The submission operation is unknown.".into()))
    }
}

/// Why a write to an assignment with an unsettled one is refused.
fn refusal(operation: &Operation) -> SubmissionError {
    match operation.state {
        OperationState::OutcomeUnknown => SubmissionError::OutcomeUnknown,
        _ => SubmissionError::InProgress,
    }
}

#[cfg(test)]
#[path = "../../tests/assignments__submissions.rs"]
mod tests;
