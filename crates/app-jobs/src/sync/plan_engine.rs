//! The plan engine: when background work runs, in what order, and whether
//! its result may be committed (`approach/core-deadline-plan`, `d/cy7j2w`):
//! lanes and their slots, leases, single-flight and joining, priority and
//! yielding, the commit gate, one-off reads, duties and the wake directive.
//! Which keys exist, why one is due or waits and how it is read is
//! [`SyncJob`]'s; the other work are duties (`engine::Duty`).
//!
//! One driver task evaluates the plan when a hint, a fact or a deadline asks
//! for it, fills each lane up to its budget, starts the duties that are due
//! and publishes the progress and the [`WakeDirective`]. A worker reads one
//! leased key, records how it ended, and takes the next key of its lane, so
//! what its reader keeps open serves several keys; a one-off read queued for
//! the lane takes the next free slot first.
#[cfg(test)]
use super::{
    super::{engine::Lease, school::KeyEnd},
    driver,
    record::record_end,
};
use super::{
    super::{
        engine::{guard, Gate, WakeDirective},
        school::{holds::Facts, keys::Lane, planner::Candidate},
        status::snapshot::Batch,
    },
    duties::{self, Slot},
    lanes::LeaseEntry,
    one_off::{self, Outcome, Pending, ReadRefused},
    presses::{Intent, Waiter},
    Planning, SyncJob,
};
use app_infra::tasks::{RuntimeTaskError, RuntimeTasks};
use app_local::store::DataStore;
use app_rules::freshness::Key;
use app_school::session::{auth::SchoolAuthService, Network};
use chrono::{DateTime, Utc};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock, Weak,
    },
    time::{Duration, Instant},
};
use tokio::sync::{watch, Notify};
use tokio_util::sync::CancellationToken;

pub(super) struct State {
    /// What the job plans from, the app's presence included.
    pub(super) job: Planning,
    pub(super) plan: Vec<Candidate>,
    pub(super) leases: HashMap<Key, LeaseEntry>,
    pub(super) busy: HashMap<Lane, usize>,
    pub(super) batches: Vec<Batch>,
    /// Keys a refresh button asked for, until they are read.
    pub(super) manual: HashMap<Key, Intent>,
    /// When each key was last asked for by hand, for the 30 s join.
    pub(super) last_manual: HashMap<Key, Instant>,
    pub(super) closed: usize,
    pub(super) stopped: bool,
    pub(super) evaluate: bool,
    pub(super) last_evaluated: Option<Instant>,
    /// When the plan next changes by time alone (`Plan::next`).
    pub(super) plan_next: Option<DateTime<Utc>>,
    /// When an OS background opportunity would next find a key due: the
    /// plan out of front, without the keys only the foreground reads.
    pub(super) background_next: Option<DateTime<Utc>>,
    pub(super) duties: Vec<Slot>,
    pub(super) last_deadline_wake: Option<DateTime<Utc>>,
    /// One-off reads waiting for a slot of their lane.
    pub(super) reads: VecDeque<Pending>,
    /// Every queued or running one-off read, by key, with its answer.
    pub(super) answers: HashMap<String, watch::Sender<Option<Outcome>>>,
    pub(super) running: HashMap<String, CancellationToken>,
    pub(super) waiters: HashMap<Key, Vec<Waiter>>,
    /// OS background opportunities in progress, by id: whether each
    /// allows the network. Android runs a network and a local one at once.
    pub(super) opportunities: HashMap<String, bool>,
}

pub(super) struct Shared {
    pub(super) job: SyncJob,
    pub(super) state: Mutex<State>,
    pub(super) gate: Arc<Gate>,
    pub(super) wake: Notify,
    pub(super) tasks: RuntimeTasks,
    pub(super) runtime: OnceLock<tokio::runtime::Handle>,
    pub(super) driving: AtomicBool,
    /// Moves after every change a waiter could be waiting for
    /// (`wait_quiet`).
    pub(super) version: watch::Sender<u64>,
    pub(super) directive: watch::Sender<WakeDirective>,
}

/// Cheap to clone.
#[derive(Clone)]
pub struct PlanEngine(pub(super) Arc<Shared>);

/// A weak handle for components the engine itself owns, so hints never keep
/// the engine alive.
#[derive(Clone)]
pub struct PlanHints(Weak<Shared>);

impl PlanHints {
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

    pub fn reevaluate(&self) {
        if let Some(engine) = self.engine() {
            engine.reevaluate();
        }
    }

    /// The engine while something else still owns it.
    pub fn engine(&self) -> Option<PlanEngine> {
        self.0.upgrade().map(PlanEngine)
    }
}

/// Admission stays closed while this lives; dropping it reopens.
pub struct AdmissionGuard {
    engine: PlanEngine,
}

impl Drop for AdmissionGuard {
    fn drop(&mut self) {
        {
            let mut state = guard(&self.engine.0.state);
            state.closed = state.closed.saturating_sub(1);
            state.job.facts.presence.resetting = state.closed > 0;
            state.evaluate = true;
        }
        self.engine.0.wake.notify_one();
    }
}

impl PlanEngine {
    pub fn new(store: DataStore, auth: Arc<SchoolAuthService>, network: Network) -> Self {
        Self(Arc::new(Shared {
            job: SyncJob::new(store, auth),
            state: Mutex::new(State {
                job: Planning {
                    facts: Facts {
                        network,
                        ..Facts::default()
                    },
                    ..Planning::default()
                },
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

    pub(crate) fn job(&self) -> &SyncJob {
        &self.0.job
    }

    pub fn hints(&self) -> PlanHints {
        PlanHints(Arc::downgrade(&self.0))
    }

    /// Changes what the job plans from; when `change` answers true the next
    /// driver turn evaluates again. The caller wakes the driver (`wake`).
    pub(crate) fn update(&self, change: impl FnOnce(&mut Planning) -> bool) -> bool {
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
            state.job.facts.presence.foreground = foreground;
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
            state.job.facts.presence.suspended = suspended;
            state.evaluate = true;
        }
        self.0.wake.notify_one();
    }

    pub fn prepare_background_start(&self) {
        let mut state = guard(&self.0.state);
        let presence = &mut state.job.facts.presence;
        presence.foreground = false;
        presence.suspended = true;
    }

    /// Foreground is reported synchronously; a process resume can still be in flight.
    #[cfg(test)]
    pub(crate) fn in_front(&self) -> bool {
        guard(&self.0.state).job.facts.presence.foreground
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

    pub fn generation(&self) -> u64 {
        self.0.gate.generation()
    }

    /// Stops leasing, cancels in-flight reads and bumps the generation. Every
    /// commit checks its lease's generation inside the write gate, so a task
    /// of an old generation never writes. Dropping the guard reopens.
    pub async fn close_admission(&self) -> AdmissionGuard {
        {
            // Bumped under the state lock: no lease of the new generation
            // can start before admission is closed.
            let mut state = guard(&self.0.state);
            state.closed += 1;
            state.job.facts.presence.resetting = true;
            self.0.gate.bump();
            // A reset clears the sessions: a read finds out anew.
            state.job.facts.waited.clear();
            state.job.requests.clear();
            state.job.follow_lms = None;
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
                    candidate.held.is_none()
                        && SyncJob::hold(candidate, &state.job, &live, now).is_none()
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
impl PlanEngine {
    /// Runs one evaluation now and returns the plan.
    pub(crate) async fn evaluate_now(&self) -> Vec<Candidate> {
        self.evaluate().await;
        guard(&self.0.state).plan.clone()
    }

    /// `pump`'s slot assignment for `lane` (`fill_lane`), without running
    /// the new leases.
    #[cfg(not(feature = "demo"))]
    pub(crate) fn fill_for_test(&self, lane: Lane) -> Vec<Lease> {
        let live = self.0.job.live();
        let mut state = guard(&self.0.state);
        self.fill_lane(&mut state, lane, super::lanes::slots(lane), &live)
    }

    /// A lease as `pump` would make it, without running it.
    pub(crate) fn lease_for_test(&self, lane: Lane) -> Option<Lease> {
        let live = self.0.job.live();
        let mut state = guard(&self.0.state);
        self.lease_next(&mut state, lane, &live)
    }

    /// Runs `work` for `lease` under the worker's deadline and cancellation.
    #[cfg(not(feature = "demo"))]
    pub(crate) async fn bounded_for_test(
        lease: &Lease,
        work: impl std::future::Future<Output = KeyEnd>,
    ) -> KeyEnd {
        lease.bounded(work).await.unwrap_or_else(KeyEnd::cut)
    }

    /// Ends a read that `fill_for_test` leased, as its worker would.
    #[cfg(not(feature = "demo"))]
    pub(crate) async fn finish_for_test(&self, lease: Lease, end: KeyEnd) -> Option<Lease> {
        let lane = guard(&self.0.state)
            .leases
            .get(&lease.key)
            .map(|entry| entry.lane)?;
        self.finish(lane, lease, end).await
    }

    /// Records and settles a read's ending as `finish` does, without
    /// leasing the lane's next key.
    pub(crate) async fn settle_for_test(&self, lease: Lease, end: KeyEnd) {
        let written = record_end(&lease, &end).await;
        let live = self.0.job.live();
        driver::settle(&mut guard(&self.0.state), &lease, &end, &written, &live);
    }
}
