//! The person's records: one change to them, and the read models pages show.
use crate::{
    json::{project, project_input},
    types::{
        FinderPage, FinderRequest, WorkspaceChange, WorkspaceCommit, WorkspaceIntent,
        WorkspaceQuery, WorkspaceQueryResult,
    },
    SdkError, Session,
};

/// Answers to one list of queries, over one state of the records.
#[derive(Clone, Debug, uniffi::Record)]
pub struct ScheduleSnapshot {
    pub values: Vec<WorkspaceQueryResult>,
    /// The changes the values read; re-query when an event names one.
    pub reads: Vec<WorkspaceChange>,
    /// The commit sequence read before the values; drop the answer when a
    /// `WorkspaceChanged` event with a larger `seq` has been heard.
    pub seq: u64,
    /// A digest of each value's content, in order: a value whose digest
    /// equals the shown one's changed nothing, so it is not set again.
    pub hashes: Vec<String>,
    /// When the values change with time alone, with no commit to announce
    /// it (an open assignment's deadline, an exam's end): a held answer is
    /// read again from then.
    pub valid_until: Option<String>,
}

#[uniffi::export]
impl Session {
    /// Applies one intent and answers what it changed and the commit
    /// sequence; a shell queries again what reads the changes.
    pub async fn commit(&self, intent: WorkspaceIntent) -> Result<WorkspaceCommit, SdkError> {
        self.run_blocking(move |inner| {
            project(inner.core.workspace.commit(project_input(intent)?)?)
        })
        .await
    }

    /// Current version of an answer's declared dependencies, including commits
    /// whose notifications are still queued. Reads only in-memory counters.
    pub fn read_version(&self, reads: Vec<WorkspaceChange>) -> Result<u64, SdkError> {
        let _open = self.inner.hold_open()?;
        let reads: Vec<app_core::store::WorkspaceChange> = project_input(reads)?;
        Ok(self.inner.core.store.read_version(&reads))
    }

    pub async fn schedule_query(
        &self,
        queries: Vec<WorkspaceQuery>,
    ) -> Result<ScheduleSnapshot, SdkError> {
        self.run_blocking(move |inner| {
            let snapshot = inner.core.schedule_query(project_input(queries)?)?;
            Ok(ScheduleSnapshot {
                values: project(snapshot.values)?,
                reads: project(snapshot.reads)?,
                seq: snapshot.seq,
                hashes: snapshot.hashes,
                valid_until: snapshot.valid_until,
            })
        })
        .await
    }

    pub async fn finder_query(&self, request: FinderRequest) -> Result<FinderPage, SdkError> {
        self.run_blocking(move |inner| project(inner.core.finder_query(project_input(request)?)?))
            .await
    }
}
