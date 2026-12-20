//! The driver turn: evaluate, fill the lanes, start the duties, publish;
//! and a worker's way through its lane's keys.
use super::{
    super::{
        engine::Lease,
        school::{holds::Credentials, keys::Lane, KeyEnd},
        status::snapshot::FailedKey,
    },
    lanes::first_paused,
    plan_engine::State,
    presses::{answer, request_manual, want_after, INTENT_LIFETIME, MANUAL_JOIN},
    record::{record_end, Written},
    runs::update_batches,
    Ended, PlanEngine, SyncJob,
};
use app_infra::lock::Guarded;
use app_rules::freshness::Key;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

impl PlanEngine {
    pub(super) async fn drive(self) {
        loop {
            tokio::select! {
                _ = self.0.wake.notified() => {}
                _ = self.0.tasks.closed() => break,
            }
            let evaluate = std::mem::take(&mut self.0.state.guard().evaluate);
            if evaluate {
                self.evaluate().await;
            }
            self.pump();
            self.run_duties();
            self.publish();
        }
    }

    pub(super) async fn evaluate(&self) {
        let Some(inputs) = self.0.job.load_inputs().await else {
            return;
        };
        let live = self.0.job.live();
        let now = app_infra::clock::now();
        let instant = Instant::now();
        let mut state = self.0.state.guard();
        state.last_evaluated = Some(instant);
        let fresh =
            |at: Instant, lifetime: Duration| instant.saturating_duration_since(at) < lifetime;
        state
            .manual
            .retain(|_, intent| fresh(intent.at, INTENT_LIFETIME));
        state.last_manual.retain(|_, at| fresh(*at, MANUAL_JOIN));
        for asked in SyncJob::asked(&mut state.job, inputs, instant, now) {
            match asked.after {
                Some(revision) => {
                    want_after(&mut state, asked.key, asked.scope, asked.at, revision);
                }
                None => request_manual(&mut state, asked.key, asked.scope, asked.at),
            }
        }
        let manual: HashMap<Key, Option<String>> = state
            .manual
            .iter()
            .map(|(key, intent)| (key.clone(), intent.scope.clone()))
            .collect();
        // A lease holds the key it reads beside its own too.
        let leased: HashSet<Key> = state
            .leases
            .iter()
            .flat_map(|(key, entry)| std::iter::once(key).chain(&entry.beside))
            .cloned()
            .collect();
        let plan = SyncJob::plan(&mut state.job, &live, &manual, &leased, now);
        state.plan = plan.candidates;
        state.plan_next = plan.next;
        state.background_next = plan.background;
        update_batches(&mut state, instant, now);
    }

    /// Reads the lane's keys one after another, from `first`, while there are
    /// any; what the job's reader keeps open serves them all.
    pub(super) async fn work(self, lane: Lane, first: Lease) {
        let mut lease = first;
        let mut reader = None;
        loop {
            let end = lease
                .bounded(self.0.job.read(&mut reader, &lease))
                .await
                .unwrap_or_else(KeyEnd::cut);
            match self.finish(lane, lease, end).await {
                Some(next) => lease = next,
                None => return,
            }
        }
    }

    /// Records how a read ended and leases the lane's next key, if any.
    pub(super) async fn finish(&self, lane: Lane, lease: Lease, end: KeyEnd) -> Option<Lease> {
        let written = record_end(&lease, &end).await;
        let live = self.0.job.live();
        let next = {
            let mut state = self.0.state.guard();
            // A read cancelled while paused holds no slot.
            let held_slot = !state
                .leases
                .get(&lease.key)
                .is_some_and(|entry| entry.paused);
            settle(&mut state, &lease, &end, &written, &live);
            // A queued one-off read or a paused read takes the slot first
            // (`pump`).
            let yield_slot = !held_slot || first_paused(&state, lane).is_some();
            #[cfg(feature = "agent")]
            let yield_slot = yield_slot
                || state
                    .requests
                    .waiting
                    .iter()
                    .any(|pending| pending.request.lane == lane);
            let next = if yield_slot {
                None
            } else {
                self.lease_next(&mut state, lane, &live)
            };
            if next.is_none() && held_slot {
                state.free_slot(lane);
            }
            next
        };
        self.0.wake.notify_one();
        next
    }

    fn publish(&self) {
        let directive = self.next_directive();
        self.0.job.publish(self, directive);
        self.0
            .version
            .send_modify(|version| *version = version.wrapping_add(1));
    }
}

/// Folds one finished key into the job's facts, the presses it answers and
/// its run, with the key it read beside its own when that committed with it
/// (`Candidate::beside`). `live` are the facts now: a wait decided under an
/// older version of them is not kept.
pub(super) fn settle(
    state: &mut State,
    lease: &Lease,
    end: &KeyEnd,
    written: &Written,
    live: &Credentials,
) {
    let key = &lease.key;
    state.leases.remove(key);
    // The key's new freshness or backoff moves the plan's own deadline:
    // once the reads in flight are done, plan again.
    let replan = SyncJob::settled(
        &mut state.job,
        Ended {
            lease,
            end,
            written,
            plan: &state.plan,
            credentials: live,
        },
    );
    if state.leases.is_empty() || replan {
        state.evaluate = true;
    }
    answer(state, lease, key, end);
    // The key read beside this one is answered by its commit, as if leased
    // on its own; one that did not commit is planned on its own again.
    match &written.beside {
        Some((beside, _)) => answer(state, lease, beside, end),
        None if lease.beside.is_some() => state.evaluate = true,
        None => {}
    }
    if let Some(batch) = state
        .batches
        .iter_mut()
        .find(|batch| batch.run == lease.run && batch.open())
    {
        batch.running.remove(key);
        match end {
            KeyEnd::Done { changed } => {
                log::debug!(target: "app_jobs::engine", "{key} committed, {changed} rows changed");
                batch.done.insert(key.clone());
            }
            KeyEnd::Failed { kind, reason, .. } => {
                log::warn!(target: "app_jobs::engine", "{key} failed ({kind}): {reason}");
                batch.failed.insert(
                    key.clone(),
                    FailedKey {
                        kind: kind.clone(),
                        retry: written.after.as_ref().and_then(|state| state.next_eligible),
                        reason: reason.clone(),
                    },
                );
            }
            // Still due: the next plan holds or reads it again.
            _ => {}
        }
        if batch.idle() {
            batch.finished_at = Some(Instant::now());
        }
    }
    state
        .batches
        .retain(|batch| !(batch.idle() && batch.finished_at.is_some() && batch.failed.is_empty()));
}
