//! Lanes: who gets a free slot, which read gives its slot up, and the lease
//! each slot is taken with (`d/cy7j2w`).
#[cfg(feature = "agent")]
use super::ReadRefused;
use super::{
    super::{
        engine::{Lease, LeaseControl, Pass, Priority, Tier},
        school::{holds::Credentials, keys::Lane, planner::Candidate},
    },
    plan_engine::State,
    PlanEngine, SyncJob,
};
use app_infra::lock::Guarded;
use app_rules::freshness::Key;
use app_school::session::KEY_DEADLINE;
use chrono::{DateTime, Utc};
use std::{
    cmp::Reverse,
    sync::{atomic::Ordering, Arc},
};
use tokio_util::sync::CancellationToken;

pub(super) struct LeaseEntry {
    pub(super) cancel: CancellationToken,
    pub(super) lane: Lane,
    /// How much its read is wanted, as the plan ranked it when leased:
    /// lower first (`Rank`).
    rank: Rank,
    control: Arc<LeaseControl>,
    /// The key its read also writes (`Candidate::beside`).
    pub(super) beside: Option<Key>,
    pub(super) front_only: bool,
    /// Paused at a safe point, its lane slot given up (`Lease::checkpoint`).
    pub(super) paused: bool,
}

/// How a key ranks for its lane: tier first, then priority (higher first).
type Rank = (Tier, Reverse<Priority>);

fn rank(candidate: &Candidate) -> Rank {
    (candidate.tier, Reverse(candidate.priority))
}

/// How many keys `lane` reads at once.
#[cfg(all(test, not(feature = "demo")))]
pub(super) fn slots(lane: Lane) -> usize {
    Lane::SLOTS
        .iter()
        .find(|(known, _)| *known == lane)
        .map_or(0, |(_, slots)| *slots)
}

impl State {
    fn busy(&self, lane: Lane) -> usize {
        self.busy.get(&lane).copied().unwrap_or(0)
    }

    fn take_slot(&mut self, lane: Lane) {
        *self.busy.entry(lane).or_default() += 1;
    }

    pub(super) fn free_slot(&mut self, lane: Lane) {
        if let Some(busy) = self.busy.get_mut(&lane) {
            *busy = busy.saturating_sub(1);
        }
    }
}

impl PlanEngine {
    /// Leases due keys into every lane with room.
    pub(super) fn pump(&self) {
        let Some(handle) = self.0.runtime.get().cloned() else {
            return;
        };
        let mut started = Vec::new();
        let live = self.0.job.live();
        {
            let mut state = self.0.state.guard();
            if state.closed > 0 || state.stopped {
                return;
            }
            for (lane, slots) in Lane::SLOTS {
                #[cfg(feature = "agent")]
                while state.busy(lane) < slots {
                    let Some(index) = state
                        .requests
                        .waiting
                        .iter()
                        .position(|pending| pending.request.lane == lane)
                    else {
                        break;
                    };
                    let Some(pending) = state.requests.waiting.remove(index) else {
                        break;
                    };
                    let key = pending.request.key.clone();
                    // The facts may have moved while it queued (the app
                    // went out of front, the network dropped).
                    if let Some(held) =
                        SyncJob::lane_hold(lane, &state.job, app_infra::clock::now())
                    {
                        if let Some(sender) = state.requests.answers.remove(&key) {
                            sender.send_replace(Some(Err(ReadRefused::Held(held))));
                        }
                        continue;
                    }
                    let cancel = CancellationToken::new();
                    state.requests.running.insert(key.clone(), cancel.clone());
                    state.take_slot(lane);
                    if !self
                        .0
                        .tasks
                        .spawn_on(&handle, self.clone().run_request(pending, cancel))
                    {
                        state.requests.running.remove(&key);
                        state.free_slot(lane);
                        if let Some(sender) = state.requests.answers.remove(&key) {
                            sender.send_replace(Some(Err(ReadRefused::Stopped)));
                        }
                    }
                }
                for lease in self.fill_lane(&mut state, lane, slots, &live) {
                    started.push((lane, lease));
                }
            }
        }
        for (lane, lease) in started {
            let key = lease.key.clone();
            if !self
                .0
                .tasks
                .spawn_on(&handle, self.clone().work(lane, lease))
            {
                let mut state = self.0.state.guard();
                state.leases.remove(&key);
                state.free_slot(lane);
            }
        }
    }

    /// Gives `lane`'s free slots out, in rank order: a paused read takes its
    /// slot back unless a ready key ranks before it, otherwise the next
    /// ready key is leased. A full lane with a ready key ranked before one
    /// of its reads asks that read to give way at its next safe point
    /// (`d/cy7j2w`). Returns the new leases, to be run.
    pub(super) fn fill_lane(
        &self,
        state: &mut State,
        lane: Lane,
        slots: usize,
        live: &Credentials,
    ) -> Vec<Lease> {
        let now = app_infra::clock::now();
        let mut leased = Vec::new();
        while state.busy(lane) < slots {
            let waiting = ready_index(state, lane, live, now).map(|index| rank(&state.plan[index]));
            if let Some((key, paused)) = first_paused(state, lane) {
                if waiting.is_none_or(|waiting| paused <= waiting) {
                    resume(state, &key);
                    continue;
                }
            }
            let Some(lease) = self.lease_next(state, lane, live) else {
                if let Some((key, _)) = first_paused(state, lane) {
                    resume(state, &key);
                    continue;
                }
                break;
            };
            state.take_slot(lane);
            leased.push(lease);
        }
        if state.busy(lane) >= slots {
            ask_to_yield(state, lane, live, now);
        }
        leased
    }

    /// The first ready key of `lane` in plan order, leased. Each key's hold
    /// is asked again with the facts as they are now: the plan may be older
    /// than a read that just ended waiting.
    pub(super) fn lease_next(
        &self,
        state: &mut State,
        lane: Lane,
        live: &Credentials,
    ) -> Option<Lease> {
        if state.closed > 0 || state.stopped {
            return None;
        }
        let now = app_infra::clock::now();
        let index = ready_index(state, lane, live, now)?;
        let candidate = state.plan.remove(index);
        let batch = state
            .batches
            .iter_mut()
            .find(|batch| batch.open() && batch.pending.contains(&candidate.key));
        let run = match batch {
            Some(batch) => {
                batch.pending.remove(&candidate.key);
                batch
                    .running
                    .insert(candidate.key.clone(), candidate.title.clone());
                batch.held = None;
                batch.run.clone()
            }
            None => uuid::Uuid::new_v4().to_string(),
        };
        let cancel = CancellationToken::new();
        let control = {
            let (hints, key) = (self.hints(), candidate.key.clone());
            Arc::new(LeaseControl::new(
                tokio::time::Instant::now() + KEY_DEADLINE,
                move || {
                    if let Some(engine) = hints.engine() {
                        engine.lease_paused(&key);
                    }
                },
            ))
        };
        state.leases.insert(
            candidate.key.clone(),
            LeaseEntry {
                cancel: cancel.clone(),
                lane,
                rank: rank(&candidate),
                control: control.clone(),
                beside: candidate.beside.clone(),
                front_only: candidate.front_only,
                paused: false,
            },
        );
        let resources = std::iter::once(&candidate.key)
            .chain(&candidate.beside)
            .map(|key| (key.clone(), self.0.gate.resource(key)))
            .collect();
        Some(Lease {
            key: candidate.key,
            run,
            locator: candidate.locator,
            depth: candidate.depth,
            started: now,
            cancel,
            store: self.0.job.store.clone(),
            pass: Pass {
                gate: self.0.gate.clone(),
                generation: self.0.gate.generation(),
                resources,
            },
            beside: candidate.beside,
            control,
        })
    }

    /// `key`'s read paused at a safe point (`Lease::checkpoint`): its slot
    /// is free for the read that asked for it.
    fn lease_paused(&self, key: &Key) {
        {
            let mut state = self.0.state.guard();
            let Some(entry) = state.leases.get_mut(key) else {
                return;
            };
            if entry.paused {
                return;
            }
            entry.paused = true;
            let lane = entry.lane;
            state.free_slot(lane);
            state.evaluate = true;
        }
        self.0.wake.notify_one();
    }
}

/// The first ready key of `lane` in plan order: due, not held, not leased.
fn ready_index(state: &State, lane: Lane, live: &Credentials, now: DateTime<Utc>) -> Option<usize> {
    state.plan.iter().position(|candidate| {
        candidate.lane == lane
            && candidate.held.is_none()
            && !state.leases.contains_key(&candidate.key)
            // Nor the key a lease reads beside its own, paused or not.
            && !state
                .leases
                .values()
                .any(|entry| entry.beside.as_ref() == Some(&candidate.key))
            && SyncJob::hold(candidate, &state.job, live, now).is_none()
    })
}

/// The paused read of `lane` that ranks first, if any.
pub(super) fn first_paused(state: &State, lane: Lane) -> Option<(Key, Rank)> {
    state
        .leases
        .iter()
        .filter(|(_, entry)| entry.lane == lane && entry.paused)
        .map(|(key, entry)| (key.clone(), entry.rank))
        .min_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)))
}

/// Hands `key`'s paused read its slot back.
fn resume(state: &mut State, key: &Key) {
    if let Some(entry) = state.leases.get_mut(key) {
        entry.paused = false;
        *state.busy.entry(entry.lane).or_default() += 1;
        entry.control.resumed.notify_one();
    }
}

/// When `lane` is full and a ready key ranks before a running read, asks
/// the last-ranked running read to give the lane up at its next safe point.
fn ask_to_yield(state: &State, lane: Lane, live: &Credentials, now: DateTime<Utc>) {
    let Some(waiting) = ready_index(state, lane, live, now).map(|i| rank(&state.plan[i])) else {
        return;
    };
    let last = state
        .leases
        .values()
        .filter(|entry| entry.lane == lane && !entry.paused)
        .max_by_key(|entry| entry.rank);
    if let Some(entry) = last.filter(|entry| waiting < entry.rank) {
        entry.control.asked.store(true, Ordering::Release);
    }
}
