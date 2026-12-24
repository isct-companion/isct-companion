//! The right to read one key, for as long as the engine grants it.
use super::{gate::Pass, Depth};
use app_infra::lock::Guarded;
use app_local::store::DataStore;
use app_rules::freshness::Key;
use chrono::{DateTime, Utc};
use std::{
    future::Future,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// Why the engine ended a read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Cut {
    Cancelled,
    Expired,
}

/// The right to read one key, with what its reader needs.
pub(crate) struct Lease {
    pub(crate) key: Key,
    /// Correlates the stored records of one run in the snapshot.
    pub(crate) run: String,
    pub(crate) depth: Depth,
    pub(crate) started: DateTime<Utc>,
    pub(crate) cancel: CancellationToken,
    pub(crate) store: DataStore,
    pub(crate) pass: Pass,
    /// The key the read writes beside its own (`Candidate::beside`).
    pub(crate) beside: Option<Key>,
    pub(crate) control: Arc<LeaseControl>,
}

/// What the engine and a running read share beyond cancellation: a
/// deadline that a pause does not use up, and the request to give the lane
/// to a read that needs it more (`d/cy7j2w`).
pub(crate) struct LeaseControl {
    clock: Mutex<Clock>,
    /// The clock paused or resumed.
    moved: Notify,
    /// The engine wants the lane back at the next safe point.
    pub(crate) asked: AtomicBool,
    /// The engine gave the lane back.
    pub(crate) resumed: Notify,
    paused: Box<dyn Fn() + Send + Sync>,
    /// The key read beside the lease's own committed with it.
    beside: AtomicBool,
    /// A commit is running on a blocking thread.
    committing: AtomicBool,
}

/// A read's time budget: running towards a deadline, or stopped with what
/// was left while the read is paused.
#[derive(Clone, Copy)]
enum Clock {
    Running(tokio::time::Instant),
    Paused(std::time::Duration),
}

impl LeaseControl {
    pub(crate) fn new(
        deadline: tokio::time::Instant,
        paused: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            clock: Mutex::new(Clock::Running(deadline)),
            moved: Notify::new(),
            asked: AtomicBool::new(false),
            resumed: Notify::new(),
            paused: Box::new(paused),
            beside: AtomicBool::new(false),
            committing: AtomicBool::new(false),
        }
    }

    /// When the read must have ended if it runs on from now.
    fn deadline(&self) -> tokio::time::Instant {
        match *self.clock.guard() {
            Clock::Running(deadline) => deadline,
            Clock::Paused(left) => tokio::time::Instant::now() + left,
        }
    }

    /// Waits until the running clock passes the deadline; a paused clock
    /// never expires.
    async fn expired(&self) {
        loop {
            let moved = self.moved.notified();
            tokio::pin!(moved);
            moved.as_mut().enable();
            let clock = *self.clock.guard();
            match clock {
                Clock::Running(deadline) => tokio::select! {
                    () = tokio::time::sleep_until(deadline) => {
                        if matches!(*self.clock.guard(), Clock::Running(at) if at <= tokio::time::Instant::now()) {
                            return;
                        }
                    }
                    () = moved => {}
                },
                Clock::Paused(_) => moved.await,
            }
        }
    }

    /// Waits until no commit is running.
    async fn committed(&self) {
        loop {
            let moved = self.moved.notified();
            tokio::pin!(moved);
            moved.as_mut().enable();
            if !self.committing.load(Ordering::Acquire) {
                return;
            }
            moved.await;
        }
    }

    fn pause(&self) {
        {
            let mut clock = self.clock.guard();
            if let Clock::Running(deadline) = *clock {
                *clock =
                    Clock::Paused(deadline.saturating_duration_since(tokio::time::Instant::now()));
            }
        }
        self.moved.notify_waiters();
    }

    fn resume(&self) {
        {
            let mut clock = self.clock.guard();
            if let Clock::Paused(left) = *clock {
                *clock = Clock::Running(tokio::time::Instant::now() + left);
            }
        }
        self.moved.notify_waiters();
    }
}

impl Lease {
    /// The read committed the key it reads beside its own in its
    /// transaction.
    pub(crate) fn landed_beside(&self) {
        self.control.beside.store(true, Ordering::Release);
    }

    /// The key that committed beside the lease's own, if one did.
    pub(crate) fn beside_landed(&self) -> Option<&Key> {
        self.beside
            .as_ref()
            .filter(|_| self.control.beside.load(Ordering::Acquire))
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// When the read must have ended, its pauses left out.
    pub(crate) fn deadline(&self) -> tokio::time::Instant {
        self.control.deadline()
    }

    /// A safe point between two complete exchanges with the source: when a
    /// read that needs the lane more is waiting, this read gives its slot
    /// and session up until the engine hands them back, and the pause does
    /// not count against its deadline (`d/cy7j2w`). A cancel ends the pause.
    pub(crate) async fn checkpoint(&self) {
        let control = &self.control;
        if !control.asked.swap(false, Ordering::AcqRel) {
            return;
        }
        let resumed = control.resumed.notified();
        tokio::pin!(resumed);
        resumed.as_mut().enable();
        control.pause();
        (control.paused)();
        tokio::select! {
            () = resumed => {}
            () = self.cancel.cancelled() => {}
        }
        control.resume();
    }

    /// Runs a commit on a blocking thread, which dropping the future cannot
    /// stop. Until it ends, the deadline is paused and a cancel waits, so a
    /// read that landed is never recorded as timed out or cancelled.
    pub(crate) async fn commit<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, tokio::task::JoinError> {
        self.control.committing.store(true, Ordering::Release);
        self.control.pause();
        let result = tokio::task::spawn_blocking(work).await;
        self.control.committing.store(false, Ordering::Release);
        self.control.resume();
        result
    }

    /// Races a read against its lease's cancellation and its deadline, which
    /// a pause at a safe point moves later. A commit in progress ends first.
    pub(crate) async fn bounded<E>(&self, work: impl Future<Output = E>) -> Result<E, Cut> {
        tokio::select! {
            biased;
            () = async {
                self.cancel.cancelled().await;
                self.control.committed().await;
            } => Err(Cut::Cancelled),
            ended = work => Ok(ended),
            () = self.control.expired() => Err(Cut::Expired),
        }
    }

    /// A lease outside any engine, for executor tests.
    #[cfg(test)]
    pub(crate) fn alone(store: DataStore, key: Key, deadline: std::time::Duration) -> Self {
        Self {
            key,
            run: uuid::Uuid::new_v4().to_string(),
            depth: Depth::Full,
            started: app_infra::clock::now(),
            cancel: CancellationToken::new(),
            store,
            pass: Pass {
                gate: Arc::default(),
                generation: 0,
                resources: Vec::new(),
            },
            beside: None,
            control: Arc::new(LeaseControl::new(
                tokio::time::Instant::now() + deadline,
                || {},
            )),
        }
    }
}
