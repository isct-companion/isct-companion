//! Runs: the keys of one group that became due together, counted as they
//! finish, for the progress the shells show.
use super::{Planned, Priority, ReadJob, State};
use app_rules::freshness::failure::ReadFailure;
use app_rules::freshness::Key;
use chrono::{DateTime, Utc};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    time::{Duration, Instant},
};

/// A failed run without a retry time stays visible this long.
pub(super) const FAILURE_SHOWN: Duration = Duration::from_secs(30 * 60);

/// One failed key of a run.
pub(crate) struct FailedKey {
    pub(crate) kind: ReadFailure,
    pub(crate) retry: Option<DateTime<Utc>>,
    pub(crate) reason: String,
}

/// One run in the snapshot: the keys of one group that became due
/// together, counted as they finish.
pub(crate) struct Batch<G, H> {
    pub(crate) run: String,
    pub(crate) group: G,
    pub(crate) priority: Priority,
    pub(crate) pending: BTreeSet<Key>,
    pub(crate) running: BTreeMap<Key, Option<String>>,
    pub(crate) done: BTreeSet<Key>,
    pub(crate) failed: BTreeMap<Key, FailedKey>,
    pub(crate) held: Option<H>,
    /// `Candidate::shown`.
    pub(crate) shown: bool,
    pub(crate) finished_at: Option<Instant>,
}

impl<G, H> Batch<G, H> {
    pub(super) fn open(&self) -> bool {
        self.finished_at.is_none()
    }

    pub(super) fn idle(&self) -> bool {
        self.pending.is_empty() && self.running.is_empty()
    }
}

/// When a failed run without a retry time next leaves the snapshot.
pub(super) fn failure_leaves<J: ReadJob>(
    state: &State<J>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let instant = Instant::now();
    state
        .batches
        .iter()
        .filter(|batch| {
            batch.shown
                && batch.idle()
                && batch.failed.values().all(|failed| failed.retry.is_none())
                && !batch.failed.is_empty()
        })
        .filter_map(|batch| batch.finished_at)
        .map(|at| {
            now + chrono::Duration::from_std(
                FAILURE_SHOWN.saturating_sub(instant.saturating_duration_since(at)),
            )
            .unwrap_or_default()
        })
        .min()
}

/// Matches the new plan against the runs: due keys join their group's open
/// run (or start one), keys no longer due leave it, finished runs go once
/// their failures are retried.
pub(super) fn update_batches<J: ReadJob>(
    state: &mut State<J>,
    instant: Instant,
    now: DateTime<Utc>,
) {
    let planned: HashMap<&Key, &Planned<J>> = state
        .plan
        .iter()
        .map(|candidate| (&candidate.key, candidate))
        .collect();
    for batch in state.batches.iter_mut().filter(|batch| batch.open()) {
        batch.pending.retain(|key| planned.contains_key(key));
    }
    for candidate in &state.plan {
        let open = state
            .batches
            .iter()
            .position(|batch| batch.open() && batch.group == candidate.group);
        let index = match open {
            Some(index) => index,
            None => {
                state
                    .batches
                    .retain(|batch| batch.group != candidate.group || batch.open());
                state.batches.push(Batch {
                    run: uuid::Uuid::new_v4().to_string(),
                    group: candidate.group.clone(),
                    priority: candidate.priority,
                    pending: BTreeSet::new(),
                    running: BTreeMap::new(),
                    done: BTreeSet::new(),
                    failed: BTreeMap::new(),
                    held: None,
                    shown: candidate.shown,
                    finished_at: None,
                });
                state.batches.len() - 1
            }
        };
        let batch = &mut state.batches[index];
        batch.done.remove(&candidate.key);
        batch.failed.remove(&candidate.key);
        batch.pending.insert(candidate.key.clone());
        batch.priority = batch.priority.max(candidate.priority);
    }
    for batch in state.batches.iter_mut().filter(|batch| batch.open()) {
        let ready = batch.pending.iter().any(|key| {
            planned
                .get(key)
                .is_some_and(|candidate| candidate.held.is_none())
        });
        batch.held = if !batch.running.is_empty() || ready {
            None
        } else {
            batch.pending.iter().find_map(|key| {
                planned
                    .get(key)
                    .and_then(|candidate| candidate.held.clone())
            })
        };
        if batch.idle() {
            batch.finished_at = Some(instant);
        }
    }
    state.batches.retain(|batch| {
        if !batch.idle() {
            return true;
        }
        if batch.failed.is_empty() {
            return false;
        }
        let retry = batch
            .failed
            .values()
            .filter_map(|failed| failed.retry)
            .min();
        match retry {
            Some(retry) => retry > now,
            None => batch
                .finished_at
                .is_some_and(|at| instant.saturating_duration_since(at) < FAILURE_SHOWN),
        }
    });
}
