//! What a read leaves in the store when its executor committed nothing: the
//! key's backoff and its run row.
use super::super::{
    engine::Lease,
    public::announcements,
    school::{Gated, KeyEnd, LeaseWriter},
};
use app_local::store::sync_state::{self, RunRecord};
use app_rules::freshness::{self, failure::ReadFailure, Dataset, Key, KeyState, RunOutcome};
use chrono::{DateTime, Utc};

#[derive(Default)]
pub(crate) struct Written {
    /// The read key's, `None` when nothing is stored of it.
    pub(crate) after: Option<KeyState>,
    /// That of the key read beside it, when it committed with the read.
    pub(crate) beside: Option<(Key, KeyState)>,
}

/// Records how `lease` ended, on a blocking thread, and returns its key's
/// state after it, with the state of the key it read beside its own when
/// that committed with it (`keys::read_beside`).
pub(super) async fn record_end(lease: &Lease, end: &KeyEnd) -> Written {
    let ending = lease.ending(end);
    let beside = lease
        .beside_landed()
        .map(|key| (key.clone(), lease.store.clone()));
    tokio::task::spawn_blocking(move || {
        let after = ending.write();
        let beside = beside.and_then(|(key, store)| {
            let state = store
                .catalog_key_states(std::slice::from_ref(&key))
                .ok()?
                .pop()
                .flatten()?;
            Some((key, state))
        });
        Written { after, beside }
    })
    .await
    .unwrap_or_default()
}

/// What is recorded for a read that wrote no rows: the key's
/// backoff (unless the cause was not the key: the account, a paused host, a
/// cancel) and its `sync_runs` row, inside the lease's gate.
pub(crate) struct Ending {
    writer: LeaseWriter,
    key: Key,
    run: String,
    started: DateTime<Utc>,
    source: String,
    record: Option<(RunOutcome, ReadFailure, bool)>,
}

impl Ending {
    /// Blocking: writes the record and returns the key's state after it.
    pub(crate) fn write(self) -> Option<KeyState> {
        if let Some((outcome, kind, backoff)) = &self.record {
            let now = app_infra::clock::now();
            let written = self.writer.write(None, |transaction| {
                if *backoff {
                    sync_state::fail(transaction, &self.key, kind, now)?;
                }
                sync_state::record_run(
                    transaction,
                    &RunRecord {
                        run: &self.run,
                        key: &self.key,
                        started_at: self.started,
                        finished_at: now,
                        outcome: *outcome,
                        changed: 0,
                        requests: None,
                        bytes: None,
                        source: &self.source,
                        error_kind: Some(kind),
                    },
                )
            });
            if let Err(Gated::Failed(error)) = written {
                app_infra::diagnostics::report("sync", &error);
            }
        }
        self.writer
            .store()
            .catalog_key_states(std::slice::from_ref(&self.key))
            .ok()
            .and_then(|mut states| states.pop().flatten())
    }
}

impl Lease {
    pub(crate) fn ending(&self, end: &KeyEnd) -> Ending {
        let source = match end {
            KeyEnd::Failed { source, .. }
            | KeyEnd::Blocked { source, .. }
            | KeyEnd::Offline { source }
            | KeyEnd::HostPaused { source, .. }
            | KeyEnd::Cancelled { source }
            | KeyEnd::NotEnrolled { source } => source.clone(),
            _ => String::new(),
        };
        let source = if source.is_empty() {
            default_source(&self.key, self.locator.as_deref())
        } else {
            source
        };
        let record = match end {
            KeyEnd::Done { .. } | KeyEnd::Stale => None,
            KeyEnd::Failed { kind, .. } => Some((RunOutcome::Failed, kind.clone(), true)),
            // Waiting for the account is not the key's failure: the planner
            // holds the key until its credential facts move.
            KeyEnd::Blocked { .. } => {
                Some((RunOutcome::SignInRequired, ReadFailure::SignIn, false))
            }
            KeyEnd::Offline { .. } => Some((RunOutcome::Waiting, ReadFailure::Offline, false)),
            // A paused host is not this key's failure and leaves no run
            // (`d/kt8ts2`): the planner holds every key of the host.
            KeyEnd::HostPaused { .. } => None,
            KeyEnd::Cancelled { .. } => {
                Some((RunOutcome::Cancelled, ReadFailure::Cancelled, false))
            }
            KeyEnd::NotEnrolled { .. } => {
                Some((RunOutcome::Waiting, ReadFailure::NotEnrolled, false))
            }
        };
        Ending {
            writer: self.writer(),
            key: self.key.clone(),
            run: self.run.clone(),
            started: self.started,
            source,
            record,
        }
    }
}

/// Canonical `sync_runs.source` of a key whose reader did not name one.
fn default_source(key: &Key, locator: Option<&str>) -> String {
    match key.dataset {
        Dataset::LmsEnrolment
        | Dataset::LmsDeadlines
        | Dataset::LmsCourse
        | Dataset::LmsAssign
        | Dataset::LmsHistory => app_school::moodle::source(key.dataset).into(),
        Dataset::KyomuPage => app_rules::school::kyomu::page_url(&key.key)
            .and_then(|url| url::Url::parse(&url).ok())
            .map(|url| freshness::source_of_url(&url))
            .unwrap_or_default(),
        Dataset::Reference => locator.unwrap_or_default().into(),
        Dataset::Announcements => announcements::URL.into(),
    }
}
