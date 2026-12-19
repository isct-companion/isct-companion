//! When background work runs, in what order, and whether its result may be
//! committed (`approach/core-deadline-plan`, `d/cy7j2w`): lanes and their
//! slots, leases, single-flight and joining, priority and yielding, the
//! commit gate, one-off reads, duties and the wake directive. Not what any
//! of it is: the keyed reads are a [`ReadJob`]'s, the other work are
//! [`Duty`]s, and nothing here names a host, a dataset, a table or an
//! account.
//!
//! One driver task evaluates the plan when a hint, a fact or a deadline asks
//! for it, fills each lane up to its budget, starts the duties that are due
//! and publishes the progress and the [`WakeDirective`]. A worker reads one
//! leased key, records how it ended, and takes the next key of its lane, so
//! what its reader keeps open serves several keys; a one-off read queued for
//! the lane takes the next free slot first.
#![expect(
    private_bounds,
    reason = "Only app-jobs supplies ReadJob implementations. Core uses the concrete sync engine."
)]

mod driver;
mod duties;
mod gate;
mod job;
mod lanes;
mod lease;
mod one_off;
mod presses;
mod runs;
mod wake;

use app_rules::freshness::Key;
pub use duties::Duty;
pub(crate) use gate::{GateGuard, Pass};
pub(crate) use job::{
    Asked, Candidate, Cut, Depth, Ended, Plan, Planned, Presence, ReadEnd, ReadJob, Tier, Verdict,
    Written,
};
pub(crate) use lease::Lease;
#[cfg(any(test, feature = "agent"))]
pub(crate) use one_off::OneOff;
pub use one_off::ReadRefused;
pub(crate) use presses::INTENT_LIFETIME;
pub(crate) use runs::{Batch, FailedKey};
pub use wake::{BackgroundRequest, BackgroundWork, OpportunityEnd, WakeDirective};

use app_infra::tasks::{RuntimeTaskError, RuntimeTasks};
use chrono::{DateTime, Utc};
use duties::Slot;
use gate::Gate;
use lanes::LeaseEntry;
use one_off::{Outcome, Pending};
use presses::{Intent, Waiter};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak,
    },
    time::{Duration, Instant},
};
use tokio::sync::{watch, Notify};
use tokio_util::sync::CancellationToken;

/// Interactive beats Visible beats Background. A higher tier is leased
/// first but never interrupts a key that is already being read.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "SyncPriority"))]
#[serde(rename_all = "kebab-case")]
pub enum Priority {
    Background,
    Visible,
    Interactive,
}

/// Locks `mutex`, also after a holder panicked.
pub(super) fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct State<J: ReadJob> {
    /// What the job plans from, the app's presence included.
    job: J::State,
    plan: Vec<Planned<J>>,
    leases: HashMap<Key, LeaseEntry<J::Lane>>,
    busy: HashMap<J::Lane, usize>,
    batches: Vec<Batch<J::Group, J::Held>>,
    /// Keys a refresh button asked for, until they are read.
    manual: HashMap<Key, Intent>,
    /// When each key was last asked for by hand, for the 30 s join.
    last_manual: HashMap<Key, Instant>,
    closed: usize,
    stopped: bool,
    evaluate: bool,
    last_evaluated: Option<Instant>,
    /// When the plan next changes by time alone (`Plan::next`).
    plan_next: Option<DateTime<Utc>>,
    /// When an OS background opportunity would next find a key due: the
    /// plan out of front, without the keys only the foreground reads.
    background_next: Option<DateTime<Utc>>,
    duties: Vec<Slot>,
    last_deadline_wake: Option<DateTime<Utc>>,
    /// One-off reads waiting for a slot of their lane.
    reads: VecDeque<Pending<J::Lane>>,
    /// Every queued or running one-off read, by key, with its answer.
    answers: HashMap<String, watch::Sender<Option<Outcome<J::Held>>>>,
    running: HashMap<String, CancellationToken>,
    waiters: HashMap<Key, Vec<Waiter<J::Held>>>,
    /// OS background opportunities in progress, by id: whether each
    /// allows the network. Android runs a network and a local one at once.
    opportunities: HashMap<String, bool>,
}

impl<J: ReadJob> State<J> {
    fn presence(&self) -> &Presence {
        self.job.as_ref()
    }

    fn presence_mut(&mut self) -> &mut Presence {
        self.job.as_mut()
    }
}

struct Shared<J: ReadJob> {
    job: J,
    store: J::Store,
    state: Mutex<State<J>>,
    gate: Arc<Gate>,
    wake: Notify,
    tasks: RuntimeTasks,
    runtime: OnceLock<tokio::runtime::Handle>,
    driving: AtomicBool,
    /// Moves after every change a waiter could be waiting for
    /// (`wait_quiet`).
    version: watch::Sender<u64>,
    directive: watch::Sender<WakeDirective>,
}

/// The engine over one job's keyed reads. Cheap to clone.
pub struct PlanEngine<J: ReadJob>(Arc<Shared<J>>);

impl<J: ReadJob> Clone for PlanEngine<J> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// A weak handle for components the engine itself owns, so hints never keep
/// the engine alive.
pub struct PlanHints<J: ReadJob>(Weak<Shared<J>>);

impl<J: ReadJob> Clone for PlanHints<J> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<J: ReadJob> PlanHints<J> {
    /// Hints sent to nothing; for components built without an engine.
    #[cfg(test)]
    pub(crate) fn detached() -> Self {
        Self(Weak::new())
    }

    /// A duty brought its next time forward (`PlanEngine::duties_changed`).
    pub fn duties_changed(&self) {
        if let Some(engine) = self.engine() {
            engine.duties_changed();
        }
    }

    /// `PlanEngine::reevaluate`.
    pub fn reevaluate(&self) {
        if let Some(engine) = self.engine() {
            engine.reevaluate();
        }
    }

    /// The engine while something else still owns it.
    pub fn engine(&self) -> Option<PlanEngine<J>> {
        self.0.upgrade().map(PlanEngine)
    }
}

/// Admission stays closed while this lives; dropping it reopens.
pub struct AdmissionGuard<J: ReadJob> {
    engine: PlanEngine<J>,
}

impl<J: ReadJob> Drop for AdmissionGuard<J> {
    fn drop(&mut self) {
        {
            let mut state = guard(&self.engine.0.state);
            state.closed = state.closed.saturating_sub(1);
            state.presence_mut().resetting = state.closed > 0;
            state.evaluate = true;
        }
        self.engine.0.wake.notify_one();
    }
}

/// The engine's side of what the job publishes.
pub(crate) struct Progress<'a, J: ReadJob> {
    pub(crate) generation: u64,
    pub(crate) resetting: bool,
    pub(crate) batches: &'a [Batch<J::Group, J::Held>],
    pub(crate) leased: &'a HashSet<Key>,
    pub(crate) plan: &'a [Planned<J>],
    pub(crate) job: &'a J::State,
}

impl<J: ReadJob> PlanEngine<J> {
    /// The engine over `job`, whose readers write to `store`.
    pub(crate) fn over(job: J, store: J::Store, state: J::State) -> Self {
        Self(Arc::new(Shared {
            job,
            store,
            state: Mutex::new(State {
                job: state,
                plan: Vec::new(),
                leases: HashMap::new(),
                busy: HashMap::new(),
                batches: Vec::new(),
                manual: HashMap::new(),
                last_manual: HashMap::new(),
                closed: 0,
                stopped: false,
                evaluate: true,
                last_evaluated: None,
                plan_next: None,
                background_next: None,
                duties: Vec::new(),
                last_deadline_wake: None,
                reads: VecDeque::new(),
                answers: HashMap::new(),
                running: HashMap::new(),
                waiters: HashMap::new(),
                opportunities: HashMap::new(),
            }),
            gate: Arc::new(Gate::default()),
            wake: Notify::new(),
            tasks: RuntimeTasks::default(),
            runtime: OnceLock::new(),
            driving: AtomicBool::new(false),
            version: watch::channel(0).0,
            directive: watch::channel(WakeDirective::default()).0,
        }))
    }

    pub(crate) fn job(&self) -> &J {
        &self.0.job
    }

    pub fn hints(&self) -> PlanHints<J> {
        PlanHints(Arc::downgrade(&self.0))
    }

    /// Changes what the job plans from; when `change` answers true the next
    /// driver turn evaluates again. The caller wakes the driver (`wake`).
    pub(crate) fn update(&self, change: impl FnOnce(&mut J::State) -> bool) -> bool {
        let mut state = guard(&self.0.state);
        let evaluate = change(&mut state.job);
        if evaluate {
            state.evaluate = true;
        }
        evaluate
    }

    /// Another driver turn: lanes, duties and the published progress are
    /// looked at again; the plan only when a change asked for it.
    pub(crate) fn wake(&self) {
        self.0.wake.notify_one();
    }

    /// Stored facts changed outside a key (saved credentials, settings):
    /// evaluate again on the next driver turn.
    pub(crate) fn reevaluate(&self) {
        guard(&self.0.state).evaluate = true;
        self.0.wake.notify_one();
    }

    /// The app came to the front or left it. Out of front, the reads only
    /// the foreground makes stop.
    pub(crate) fn set_foreground(&self, foreground: bool) {
        {
            let mut state = guard(&self.0.state);
            state.presence_mut().foreground = foreground;
            if !foreground {
                for lease in state.leases.values().filter(|lease| lease.front_only) {
                    lease.cancel.cancel();
                }
            }
            state.evaluate = true;
        }
        self.0.wake.notify_one();
    }

    /// The OS suspended the app or let it run again.
    pub(crate) fn set_suspended(&self, suspended: bool) {
        {
            let mut state = guard(&self.0.state);
            state.presence_mut().suspended = suspended;
            state.evaluate = true;
        }
        self.0.wake.notify_one();
    }

    pub fn prepare_background_start(&self) {
        let mut state = guard(&self.0.state);
        let presence = state.presence_mut();
        presence.foreground = false;
        presence.suspended = true;
    }

    /// Foreground is reported synchronously; a process resume can still be in flight.
    #[cfg(test)]
    pub(crate) fn in_front(&self) -> bool {
        guard(&self.0.state).presence().foreground
    }

    /// Reads the progress as it is now, for the job's snapshot.
    pub(crate) fn progress<T>(&self, read: impl FnOnce(Progress<'_, J>) -> T) -> T {
        let state = guard(&self.0.state);
        let leased: HashSet<Key> = state.leases.keys().cloned().collect();
        read(Progress {
            generation: self.0.gate.generation(),
            resetting: state.closed > 0,
            batches: &state.batches,
            leased: &leased,
            plan: &state.plan,
            job: &state.job,
        })
    }

    /// Starts the driver on the shell's runtime. Later calls do nothing.
    pub fn start(&self, handle: &tokio::runtime::Handle) -> Result<(), RuntimeTaskError> {
        let _ = self.0.runtime.set(handle.clone());
        if self.0.driving.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let engine = self.clone();
        if !self.0.tasks.spawn_on(handle, engine.drive()) {
            self.0.driving.store(false, Ordering::Release);
            return Err(RuntimeTaskError::Stopped);
        }
        // The planner evaluates once at start.
        guard(&self.0.state).evaluate = true;
        self.0.wake.notify_one();
        Ok(())
    }

    /// A hint from a thread inside a runtime starts the driver too, so a
    /// shell that never called `start` still syncs once it wakes Core.
    pub(crate) fn ensure_started(&self) {
        if self.0.driving.load(Ordering::Acquire) {
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let _ = self.start(&handle);
        }
    }

    /// What a lease taken at `generation` would show the gate.
    #[cfg(feature = "test-support")]
    pub(crate) fn pass_for_test(&self, generation: u64) -> Pass {
        Pass {
            gate: self.0.gate.clone(),
            generation,
            resources: Vec::new(),
        }
    }

    pub fn generation(&self) -> u64 {
        self.0.gate.generation()
    }

    /// Stops leasing, cancels in-flight reads, bumps the generation and lets
    /// the job forget (`forget`). Every commit checks its lease's generation
    /// inside the write gate, so a task of an old generation never writes.
    /// Dropping the guard reopens.
    pub(crate) async fn close(&self, forget: impl FnOnce(&mut J::State)) -> AdmissionGuard<J> {
        {
            // Bumped under the state lock: no lease of the new generation
            // can start before admission is closed.
            let mut state = guard(&self.0.state);
            state.closed += 1;
            state.presence_mut().resetting = true;
            self.0.gate.bump();
            forget(&mut state.job);
            for lease in state.leases.values() {
                lease.cancel.cancel();
            }
            one_off::cancel_requests(&mut state);
            state.plan.clear();
            state.batches.clear();
            state.manual.clear();
            state.last_manual.clear();
            state.evaluate = true;
        }
        self.0.wake.notify_one();
        tokio::task::yield_now().await;
        AdmissionGuard {
            engine: self.clone(),
        }
    }

    /// Evaluates once more, then waits until no key is leased, none the
    /// facts allow is left to lease, no one-off read is queued or running
    /// and no duty the facts allow runs or is due, at most `limit`. An OS
    /// background opportunity holds the process open this long.
    pub async fn wait_quiet(&self, limit: Duration) -> bool {
        let since = Instant::now();
        let deadline = tokio::time::Instant::now() + limit;
        // Subscribed before the first look, so no change is missed.
        let mut changes = self.0.version.subscribe();
        self.reevaluate();
        loop {
            if self.quiet(since) {
                return true;
            }
            match tokio::time::timeout_at(deadline, changes.changed()).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) | Err(_) => return self.quiet(since),
            }
        }
    }

    fn quiet(&self, since: Instant) -> bool {
        let live = self.0.job.live();
        let duties = {
            let state = guard(&self.0.state);
            let now = app_infra::clock::now();
            let reads_quiet = !state.evaluate
                && state.last_evaluated.is_some_and(|at| at >= since)
                && state.leases.is_empty()
                && state.reads.is_empty()
                && state.running.is_empty()
                && !state.plan.iter().any(|candidate| {
                    candidate.held.is_none() && J::hold(candidate, &state.job, &live, now).is_none()
                });
            if !reads_quiet || state.duties.iter().any(|slot| slot.running) {
                return false;
            }
            let allowed = duties::allowed_work(&state);
            state
                .duties
                .iter()
                .filter(|slot| allowed(slot.duty.work()))
                .map(|slot| slot.duty.clone())
                .collect::<Vec<_>>()
        };
        !duties.iter().any(|duty| {
            duty.next_due()
                .is_some_and(|at| at <= app_infra::clock::now())
        })
    }

    /// Waits until no commit is in progress, at most `limit`.
    pub async fn wait_idle(&self, limit: Duration) -> bool {
        let mut committing = self.0.gate.committing.subscribe();
        tokio::time::timeout(limit, committing.wait_for(|count| *count == 0))
            .await
            .is_ok_and(|waited| waited.is_ok())
    }

    /// Cancels every read and waits for the driver and workers to stop.
    pub async fn shutdown(&self) {
        self.stop();
        self.0.tasks.wait().await;
    }

    /// Stops leasing, cancels reads and ends the driver without waiting, so
    /// a Core dropped without `shutdown` releases the engine and its ports.
    pub fn stop(&self) {
        {
            let mut state = guard(&self.0.state);
            state.stopped = true;
            for lease in state.leases.values() {
                lease.cancel.cancel();
            }
            one_off::cancel_requests(&mut state);
            for waiters in std::mem::take(&mut state.waiters).into_values() {
                for waiter in waiters {
                    let _ = waiter.reply.send(Err(ReadRefused::Stopped));
                }
            }
        }
        self.0.tasks.close();
    }
}

/// Drives the engine by hand: no driver task runs, so nothing reads the
/// network.
#[cfg(test)]
impl<J: ReadJob> PlanEngine<J> {
    /// Runs one evaluation now and returns the plan.
    pub(crate) async fn evaluate_now(&self) -> Vec<Planned<J>> {
        self.evaluate().await;
        guard(&self.0.state).plan.clone()
    }

    /// `pump`'s slot assignment for `lane` (`fill_lane`), without running
    /// the new leases.
    #[cfg(not(feature = "demo"))]
    pub(crate) fn fill_for_test(&self, lane: J::Lane) -> Vec<Lease<J::Store>> {
        let live = self.0.job.live();
        let mut state = guard(&self.0.state);
        self.fill_lane(&mut state, lane, lanes::slots::<J>(lane), &live)
    }

    /// A lease as `pump` would make it, without running it.
    pub(crate) fn lease_for_test(&self, lane: J::Lane) -> Option<Lease<J::Store>> {
        let live = self.0.job.live();
        let mut state = guard(&self.0.state);
        self.lease_next(&mut state, lane, &live)
    }

    /// Runs `work` for `lease` under the worker's deadline and cancellation.
    #[cfg(not(feature = "demo"))]
    pub(crate) async fn bounded_for_test(
        lease: &Lease<J::Store>,
        work: impl std::future::Future<Output = J::End>,
    ) -> J::End {
        lease.bounded(work).await
    }

    /// Ends a read that `fill_for_test` leased, as its worker would.
    #[cfg(not(feature = "demo"))]
    pub(crate) async fn finish_for_test(
        &self,
        lease: Lease<J::Store>,
        end: J::End,
    ) -> Option<Lease<J::Store>> {
        let lane = guard(&self.0.state)
            .leases
            .get(&lease.key)
            .map(|entry| entry.lane)?;
        self.finish(lane, lease, end).await
    }

    /// Records and settles a read's ending as `finish` does, without
    /// leasing the lane's next key.
    pub(crate) async fn settle_for_test(&self, lease: Lease<J::Store>, end: J::End) {
        let written = self.0.job.record(&lease, &end).await;
        let live = self.0.job.live();
        driver::settle(&mut guard(&self.0.state), &lease, &end, &written, &live);
    }
}
