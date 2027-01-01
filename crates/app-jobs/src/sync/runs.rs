//! Runs: the keys of one group that became due together, counted as they
//! finish, for the progress the shells show.
use super::{
    super::{
        school::{planner::Candidate, Held},
        status::snapshot::Batch,
    },
    plan_engine::State,
};
use app_rules::freshness::Key;
use chrono::{DateTime, Utc};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    time::{Duration, Instant},
};

/// A failed run without a retry time stays visible this long.
pub(super) const FAILURE_SHOWN: Duration = Duration::from_secs(30 * 60);

/// When a failed run without a retry time next leaves the snapshot.
pub(super) fn failure_leaves(state: &State, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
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
pub(super) fn update_batches(state: &mut State, instant: Instant, now: DateTime<Utc>) {
    let planned: HashMap<&Key, &Candidate> = state
        .plan
        .iter()
        .map(|candidate| (&candidate.key, candidate))
        .collect();
    for batch in state.batches.iter_mut().filter(|batch| batch.open()) {
        batch.pending.retain(|key| planned.contains_key(key));
    }

    for candidate in &state.plan {
        open_batch(&mut state.batches, candidate).join(candidate);
    }

    for batch in state.batches.iter_mut().filter(|batch| batch.open()) {
        batch.held = batch.waits_for(&planned);
        if batch.idle() {
            batch.finished_at = Some(instant);
        }
    }
    state
        .batches
        .retain(|batch| !batch.idle() || batch.shows_failure(instant, now));
}

/// The open run of `candidate`'s group; a new one takes the place of the
/// group's finished run.
fn open_batch<'a>(batches: &'a mut Vec<Batch>, candidate: &Candidate) -> &'a mut Batch {
    let open = batches
        .iter()
        .position(|batch| batch.open() && batch.group == candidate.group);
    let index = open.unwrap_or_else(|| {
        batches.retain(|batch| batch.group != candidate.group || batch.open());
        batches.push(Batch::new(candidate));
        batches.len() - 1
    });
    &mut batches[index]
}

impl Batch {
    fn new(candidate: &Candidate) -> Self {
        Self {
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
        }
    }

    fn join(&mut self, candidate: &Candidate) {
        self.done.remove(&candidate.key);
        self.failed.remove(&candidate.key);
        self.pending.insert(candidate.key.clone());
        self.priority = self.priority.max(candidate.priority);
    }

    /// Why the run waits; `None` while a key runs or is ready to.
    fn waits_for(&self, planned: &HashMap<&Key, &Candidate>) -> Option<Held> {
        let pending = || self.pending.iter().filter_map(|key| planned.get(key));
        if !self.running.is_empty() || pending().any(|candidate| candidate.held.is_none()) {
            return None;
        }
        pending().find_map(|candidate| candidate.held.clone())
    }

    /// Whether a finished run stays for its failures: until the first retry,
    /// or for a while when there is none.
    fn shows_failure(&self, instant: Instant, now: DateTime<Utc>) -> bool {
        if self.failed.is_empty() {
            return false;
        }
        let retries = self.failed.values().filter_map(|failed| failed.retry);
        match retries.min() {
            Some(retry) => retry > now,
            None => self
                .finished_at
                .is_some_and(|at| instant.saturating_duration_since(at) < FAILURE_SHOWN),
        }
    }
}
