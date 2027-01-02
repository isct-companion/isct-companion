//! When Core works: the facts a shell reports, the progress it shows, and the
//! time the system gives Core while the app is in front or not.
use crate::{
    json::{project, project_input},
    operation::{Operation, OperationResult},
    session::Inner,
    types::{ErrorCode, Hint, SyncSnapshot, WakeDirective},
    CoreFailure, SdkError, Session,
};
use app_core::sync::OpportunityEnd;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Keep the name reserved until Core has stopped using it, even on unwind.
struct Opportunity<'a> {
    inner: &'a Inner,
    id: &'a str,
}

impl Drop for Opportunity<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.inner.opportunities.lock() {
            active.remove(self.id);
        }
    }
}

#[uniffi::export]
impl Session {
    /// A lifecycle fact, network change, opened view or refresh button. Core
    /// decides what is due; this never waits for a read.
    pub fn sync_hint(&self, hint: Hint) -> Result<(), SdkError> {
        // Install the fact before a following timer callback or snapshot read.
        let hint = project_input(hint)?;
        let _open = self.inner.hold_open()?;
        self.inner.core.sync_hint(hint);
        Ok(())
    }

    /// The planner's current runs and sources; the same value every
    /// `sync-snapshot` event carries. Read it on start and after
    /// `StreamUpdate::SnapshotRequired`.
    pub async fn sync_snapshot(&self) -> Result<SyncSnapshot, SdkError> {
        self.run(|inner| async move { project(inner.core.sync_snapshot().await) })
            .await
    }

    /// The OS is about to suspend the process: Core stops leasing new keys
    /// and ends a sign-in under way.
    pub fn suspend(&self) -> Result<(), SdkError> {
        let _open = self.inner.hold_open()?;
        self.inner.core.suspend();
        Ok(())
    }

    /// The app is in front again.
    pub fn resume(&self) -> Result<(), SdkError> {
        let inner = &self.inner;
        let _open = inner.hold_open()?;
        inner.core.runtime.resume();
        // Only the cloud pass runs later. It can take the network and a
        // failure here has no caller waiting for an SDK error.
        if let Ok((sync, services)) = inner.cloud() {
            let sync = sync.clone();
            let services = services.clone();
            let pass = async move {
                if let Err(error) = sync.resume(services).await {
                    CoreFailure::report(&error);
                }
            };
            if !inner.tasks.spawn_on(&inner.handle, pass) {
                return Err(SdkError::closed());
            }
        }
        Ok(())
    }

    /// When Core next has work: keep one timer for `at` and call
    /// `deadline_reached` with this revision when it fires; ask the OS for a
    /// background opportunity from `background`. Read it on start and after
    /// `StreamUpdate::SnapshotRequired`, and keep the higher revision of it
    /// and the `WakeDirective` events.
    pub fn wake_directive(&self) -> Result<WakeDirective, SdkError> {
        self.inner.check_open()?;
        project(self.inner.core.wake_directive())
    }

    /// The shell's timer for directive `revision` fired. Never waits.
    pub fn deadline_reached(&self, revision: u64) -> Result<(), SdkError> {
        let _open = self.inner.hold_open()?;
        self.inner.core.deadline_reached(revision);
        Ok(())
    }

    /// One OS background opportunity (iOS BGTask, Android WorkManager),
    /// named `id`, of at most `budget_seconds`: Core reads what is due if
    /// `network` allows (signing in over HTTP when a session needs it),
    /// runs its local duties, and ends `finished` once all of it went quiet,
    /// or not when the budget ran out first. Cancelling it, or
    /// `end_background_opportunity`, ends it early: no new read starts and
    /// the reads it started stop, while local commits finish.
    pub fn begin_background_opportunity(
        &self,
        id: String,
        budget_seconds: u32,
        network: bool,
    ) -> Result<Arc<Operation>, SdkError> {
        self.inner.check_open()?;
        let started = Instant::now();
        let mut active = self
            .inner
            .opportunities
            .lock()
            .map_err(|_| SdkError::closed())?;
        if active.contains_key(&id) {
            return Err(SdkError::new(
                ErrorCode::InvalidInput,
                "Background opportunity already active",
            ));
        }

        let name = id.clone();
        let operation = self.start(true, move |inner, _, cancel| async move {
            let _reservation = Opportunity { inner: &inner, id: &id };
            let budget =
                Duration::from_secs(u64::from(budget_seconds)).saturating_sub(started.elapsed());
            if budget.is_zero() {
                return Ok(OperationResult::BackgroundOpportunity { finished: false });
            }
            let core = &inner.core;
            let finished = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    core.end_background_opportunity(&id, OpportunityEnd::Expired);
                    false
                }
                quiet = core.background_opportunity(id.clone(), budget, network) => quiet,
            };
            Ok(OperationResult::BackgroundOpportunity { finished })
        })?;
        active.insert(name, operation.cancellation.clone());
        Ok(operation)
    }

    /// The OS took opportunity `id`'s time back (its expiration handler).
    pub fn end_background_opportunity(&self, id: String) -> Result<(), SdkError> {
        self.inner.check_open()?;
        let active = self
            .inner
            .opportunities
            .lock()
            .map_err(|_| SdkError::closed())?;
        if let Some(cancel) = active.get(&id) {
            cancel.cancel();
            self.inner
                .core
                .end_background_opportunity(&id, OpportunityEnd::Expired);
        }
        Ok(())
    }
}
