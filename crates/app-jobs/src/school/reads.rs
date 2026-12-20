//! One leased read of a key: how it writes through the engine's gate, and how
//! it ends.
use crate::engine::{Cut, GateGuard, Lease, Pass};
use app_local::store::sync_state::RunRecord;
use app_local::store::{DataError, DataStore, Transaction, WorkspaceChangeSource};
use app_rules::freshness::failure::ReadFailure;
use app_rules::freshness::RunOutcome;
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::AccountWait;
use chrono::{DateTime, Utc};
use std::fmt;

/// Why a gated write did not happen.
#[derive(Debug)]
pub(crate) enum Gated<E> {
    /// The lease belongs to an earlier generation (a reset ran).
    Stale,
    Failed(E),
}

/// Writes for one lease. Cloneable into blocking workers.
#[derive(Clone)]
pub(crate) struct LeaseWriter {
    pub(crate) store: DataStore,
    pub(crate) pass: Pass,
}

impl LeaseWriter {
    pub(crate) fn store(&self) -> &DataStore {
        &self.store
    }

    /// Holds the gate while the caller writes through store methods that
    /// open their own transaction. `None`: the lease is stale.
    pub(crate) fn enter(&self) -> Option<GateGuard> {
        self.pass.enter()
    }

    /// One transaction inside the gate.
    pub(crate) fn write<T, E: From<DataError>>(
        &self,
        source: Option<WorkspaceChangeSource>,
        work: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, Gated<E>> {
        let Some(_guard) = self.enter() else {
            return Err(Gated::Stale);
        };
        self.store.write(source, work).map_err(Gated::Failed)
    }

    /// One transaction to `year`'s catalog inside the gate
    /// (`DataStore::catalog_write`).
    pub(crate) fn catalog_write<T, E: From<DataError>>(
        &self,
        year: u16,
        work: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, Gated<E>> {
        let Some(_guard) = self.enter() else {
            return Err(Gated::Stale);
        };
        self.store.catalog_write(year, work).map_err(Gated::Failed)
    }
}

impl Lease {
    pub(crate) fn writer(&self) -> LeaseWriter {
        LeaseWriter {
            store: self.store.clone(),
            pass: self.pass.clone(),
        }
    }

    /// The `sync_runs` row of a read that landed now.
    pub(crate) fn run_record<'a>(
        &'a self,
        outcome: RunOutcome,
        changed: usize,
        source: &'a str,
        finished_at: DateTime<Utc>,
    ) -> RunRecord<'a> {
        RunRecord {
            run: &self.run,
            key: &self.key,
            started_at: self.started,
            finished_at,
            outcome,
            changed,
            requests: None,
            bytes: None,
            source,
            error_kind: None,
        }
    }

    /// A lease outside any engine, for executor tests.
    #[cfg(test)]
    pub(crate) fn detached(store: &DataStore, key: app_rules::freshness::Key) -> Self {
        Self::alone(store.clone(), key, app_school::session::KEY_DEADLINE)
    }
}

/// How one key read ended. Executors commit complete reads themselves (rows,
/// freshness and the run row in one transaction); every other ending is
/// recorded by the engine.
#[derive(Debug)]
pub(crate) enum KeyEnd {
    Done {
        changed: usize,
    },
    /// Nothing landed; the key backs off.
    Failed {
        kind: ReadFailure,
        source: String,
        /// What the reader, the network or the store said, for the log and
        /// the run's row.
        reason: String,
    },
    /// The read could not reach the account's school: no credential on its
    /// path served it and none could be got. Not a failure, no backoff: the
    /// planner holds this key (at this depth) while the credential facts
    /// stay at `version`, the one the sessions decided under
    /// (`Facts::waited`), and derives anew from the facts what else waits.
    Blocked {
        profile: SchoolAuthProfile,
        wait: AccountWait,
        version: u64,
        source: String,
    },
    /// A sign-in the read needed found the shell offline and sent nothing.
    /// Not a failure, no backoff, and the refresh button's press stays: the
    /// planner holds every key while the shell reports no network.
    Offline {
        source: String,
    },
    /// The host's breaker paused it: every key of the host is held, and this
    /// key's own failure count stays.
    HostPaused {
        host: &'static str,
        until: DateTime<Utc>,
        source: String,
    },
    Cancelled {
        source: String,
    },
    /// The enrolment list no longer (or not yet) holds the course: nothing
    /// landed and nothing backs off. The planner holds the key until a list
    /// that holds the course lands, then reads it at once.
    NotEnrolled {
        source: String,
    },
    /// The lease's generation is gone; nothing was written.
    Stale,
}

impl KeyEnd {
    /// The engine ended the read itself.
    pub(crate) fn cut(by: Cut) -> Self {
        match by {
            Cut::Cancelled => Self::Cancelled {
                source: String::new(),
            },
            Cut::Expired => Self::failed(ReadFailure::Timeout, "", "the lease ran out"),
        }
    }

    /// Whether the read answered what was wanted of its key. The others
    /// leave it wanted: it waits for a fact, or was cancelled.
    pub(crate) fn settles(&self) -> bool {
        matches!(self, Self::Done { .. } | Self::Failed { .. } | Self::Stale)
    }

    /// A failure always says why: the kind alone cannot tell which part of a
    /// read went wrong. Bounded, since a storage or client error's text is
    /// not ours.
    pub(crate) fn failed(
        kind: ReadFailure,
        source: impl Into<String>,
        reason: impl fmt::Display,
    ) -> Self {
        Self::Failed {
            kind,
            source: source.into(),
            reason: reason
                .to_string()
                .chars()
                .take(MAX_FAILURE_REASON)
                .collect(),
        }
    }
}

/// Characters of a failure's reason kept for the run's row.
const MAX_FAILURE_REASON: usize = 200;
