//! The driver turn: evaluate, fill the lanes, start the duties, publish;
//! and a worker's way through its lane's keys.
use super::{
    guard,
    lanes::first_paused,
    presses::{answer, request_manual, want_after, INTENT_LIFETIME, MANUAL_JOIN},
    runs::update_batches,
    Ended, FailedKey, Lease, PlanEngine, ReadEnd, ReadJob, State, Verdict, Written,
};
use app_rules::freshness::Key;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

impl<J: ReadJob> PlanEngine<J> {
    pub(super) async fn drive(self) {
        loop {
            tokio::select! {
                _ = self.0.wake.notified() => {}
                _ = self.0.tasks.closed() => break,
            }
            let evaluate = std::mem::take(&mut guard(&self.0.state).evaluate);
            if evaluate {
                self.evaluate().await;
            }
            self.pump();
            self.run_duties();
            self.publish();
        }
    }

    pub(super) async fn evaluate(&self) {
        let Some(inputs) = self.0.job.load().await else {
            return;
        };
        let live = self.0.job.live();
        let now = app_infra::clock::now();
        let instant = Instant::now();
        let mut state = guard(&self.0.state);
        state.last_evaluated = Some(instant);
        let fresh =
            |at: Instant, lifetime: Duration| instant.saturating_duration_since(at) < lifetime;
        state
            .manual
            .retain(|_, intent| fresh(intent.at, INTENT_LIFETIME));
        state.last_manual.retain(|_, at| fresh(*at, MANUAL_JOIN));
        for asked in J::asked(&mut state.job, inputs, instant, now) {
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
        let plan = J::plan(&mut state.job, &live, &manual, &leased, now);
        state.plan = plan.candidates;
        state.plan_next = plan.next;
        state.background_next = plan.background;
        update_batches(&mut state, instant, now);
    }

    /// Reads the lane's keys one after another, from `first`, while there are
    /// any; what the job's reader keeps open serves them all.
    pub(super) async fn work(self, lane: J::Lane, first: Lease<J::Store>) {
        let mut lease = first;
        let mut reader = J::Reader::default();
        loop {
            let end = lease.bounded(self.0.job.read(&mut reader, &lease)).await;
            match self.finish(lane, lease, end).await {
                Some(next) => lease = next,
                None => return,
            }
        }
    }

    /// Records how a read ended and leases the lane's next key, if any.
    pub(super) async fn finish(
        &self,
        lane: J::Lane,
        lease: Lease<J::Store>,
        end: J::End,
    ) -> Option<Lease<J::Store>> {
        let written = self.0.job.record(&lease, &end).await;
        let live = self.0.job.live();
        let next = {
            let mut state = guard(&self.0.state);
            // A read cancelled while paused holds no slot.
            let held_slot = !state
                .leases
                .get(&lease.key)
                .is_some_and(|entry| entry.paused);
            settle(&mut state, &lease, &end, &written, &live);
            // A queued one-off read or a paused read takes the slot first
            // (`pump`).
            let next = if !held_slot
                || state
                    .reads
                    .iter()
                    .any(|pending| pending.request.lane == lane)
                || first_paused(&state, lane).is_some()
            {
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
pub(super) fn settle<J: ReadJob>(
    state: &mut State<J>,
    lease: &Lease<J::Store>,
    end: &J::End,
    written: &Written,
    live: &J::Live,
) {
    let key = &lease.key;
    state.leases.remove(key);
    // The key's new freshness or backoff moves the plan's own deadline:
    // once the reads in flight are done, plan again.
    let replan = J::settled(
        &mut state.job,
        Ended {
            lease,
            end,
            written,
            plan: &state.plan,
            live,
        },
    );
    if state.leases.is_empty() || replan {
        state.evaluate = true;
    }
    let end = end.verdict();
    answer(state, lease, key, &end);
    // The key read beside this one is answered by its commit, as if leased
    // on its own; one that did not commit is planned on its own again.
    match &written.beside {
        Some((beside, _)) => answer(state, lease, beside, &end),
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
            Verdict::Done { changed } => {
                log::debug!(target: "app_jobs::engine", "{key} committed, {changed} rows changed");
                batch.done.insert(key.clone());
            }
            Verdict::Failed { kind, reason } => {
                log::warn!(target: "app_jobs::engine", "{key} failed ({kind}): {reason}");
                batch.failed.insert(
                    key.clone(),
                    FailedKey {
                        kind: kind.clone(),
                        retry: written.after.as_ref().and_then(|state| state.next_eligible),
                        reason: reason.to_owned(),
                    },
                );
            }
            // Still due: the next plan holds or reads it again.
            Verdict::Stale | Verdict::Waits => {}
        }
        if batch.idle() {
            batch.finished_at = Some(Instant::now());
        }
    }
    state
        .batches
        .retain(|batch| !(batch.idle() && batch.finished_at.is_some() && batch.failed.is_empty()));
}
