//! The schedule and workspace read models: a page's queries answered together
//! from one view of the store. Each answer is computed by `app_rules::views`.
use super::ReadModelError;
use app_local::store::{DataError, DataStore};
use app_rules::{
    error::RuleError,
    schedule::school_reads::SchoolReads,
    views::query::{self, WorkspaceQuery, WorkspaceQueryResult},
    workspace::changes::WorkspaceChange,
};
use serde_json::Value;

#[derive(serde::Serialize)]
pub struct ScheduleQuerySnapshot {
    pub values: Vec<WorkspaceQueryResult>,
    /// The changes the values were computed from (`WorkspaceQuery::reads`);
    /// a shell re-runs the queries when an event names one.
    pub reads: Vec<WorkspaceChange>,
    /// `DataStore::commit_seq` read before the values' data.
    pub seq: u64,
    /// A digest of each value's content, in order. An answer whose digest
    /// equals the one a shell shows changed nothing it renders: the shell
    /// keeps what it has (`cp7m4s`).
    pub hashes: Vec<String>,
    /// When the values change with time alone (`changes_at`), with no
    /// commit to announce it: a shell holding them reads again from then.
    pub valid_until: Option<String>,
}

/// Evaluate a page's related queries against one coherent database snapshot.
pub(crate) fn answer(
    store: &DataStore,
    queries: Vec<WorkspaceQuery>,
) -> Result<ScheduleQuerySnapshot, ReadModelError> {
    if queries.len() > 64 {
        return Err(ReadModelError::InvalidInput(
            "Too many schedule queries.".into(),
        ));
    }
    // Read before the data, so it is never newer than what was read.
    let seq = store.commit_seq();
    let reads = query::reads_of(&queries);
    // Only the tables the queries are computed from.
    let fields = query::loaded_fields(&queries);
    let (workspace, school, _) = store.view(&fields)?;
    let values = queries
        .into_iter()
        .map(|request| query(&workspace, &school, request))
        .collect::<Result<Vec<_>, _>>()?;
    let hashes = values.iter().map(content_hash).collect::<Result<_, _>>()?;
    let valid_until = values
        .iter()
        .filter_map(query::WorkspaceQueryResult::changes_at)
        .min()
        .map(|at| at.to_utc().to_rfc3339());
    Ok(ScheduleQuerySnapshot {
        values,
        reads,
        seq,
        hashes,
        valid_until,
    })
}

/// `request` evaluated over `workspace` and the school records read with it, as
/// of now and for this build.
pub(crate) fn query(
    workspace: &Value,
    school: &SchoolReads,
    request: WorkspaceQuery,
) -> Result<WorkspaceQueryResult, RuleError> {
    query::query(
        workspace,
        school,
        request,
        app_infra::clock::now(),
        app_local::store::announcements::running_app(),
    )
}

/// The digest of `value`'s content (`ScheduleQuerySnapshot::hashes`).
fn content_hash(value: &impl serde::Serialize) -> Result<String, ReadModelError> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    serde_json::to_vec(value)
        .map_err(DataError::from)?
        .hash(&mut hasher);
    Ok(format!("{:016x}", hasher.finish()))
}
