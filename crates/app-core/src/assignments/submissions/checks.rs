//! When an LMS write whose outcome is unknown is read again.
use super::{operation::Operation, OperationState, SubmissionError, SubmissionService};
use app_infra::{diagnostics, http::BoxFuture};
use app_jobs::{
    engine::{BackgroundWork, Duty},
    sync::ReadRefused,
};
use app_rules::freshness::{backoff, Key};
use chrono::{DateTime, Utc};
use std::sync::Arc;

/// An unknown outcome is read again after this, three times longer after
/// each read that could not tell, at most `CHECK_MAX`.
pub(super) const CHECK_FIRST: i64 = 30;
pub(super) const CHECK_MAX: i64 = 6 * 60 * 60;
/// A refresh after a settled write that did not land is tried again after
/// this.
const REFRESH_RETRY: i64 = 5 * 60;
/// How long a refresh after a settled write may wait for its read.
const REFRESH_WAIT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

impl SubmissionService {
    /// The `PlanEngine`'s pass: reads every unknown write whose check has
    /// come, then the assignments settled writes changed.
    pub(crate) async fn run_due(&self) -> Result<(), SubmissionError> {
        let now = self.now();
        self.check_unknown_writes(now).await?;
        self.refresh_changed_assignments(now).await
    }

    async fn check_unknown_writes(&self, now: i64) -> Result<(), SubmissionError> {
        for (operation, checks) in self.ledger.checks_due(now)? {
            let checked = self.verify(operation, checks).await?;
            if !checked.state.settled() {
                let wait = backoff::delay(CHECK_FIRST, 3, CHECK_MAX, checks);
                self.ledger.put_off_check(&checked.id, self.now() + wait)?;
            }
        }
        Ok(())
    }

    async fn refresh_changed_assignments(&self, now: i64) -> Result<(), SubmissionError> {
        for refresh in self.ledger.refreshes_due(now)? {
            let Some(plan) = self.plan.engine() else {
                return Ok(());
            };
            let key = Key::lms_assignments(refresh.lms_course_id);
            let read = plan.refresh_key(key, refresh.revision);
            let retry = match tokio::time::timeout(REFRESH_WAIT, read).await {
                Ok(Ok(())) => None,
                Ok(Err(ReadRefused::Stopped)) => return Ok(()),
                _ => Some(self.now() + REFRESH_RETRY),
            };
            self.ledger.refreshed(&refresh.operation, retry)?;
        }
        Ok(())
    }

    /// An unknown write has a check queued.
    pub(super) fn ensure_checked(&self, operation: &Operation) -> Result<(), SubmissionError> {
        if operation.state == OperationState::OutcomeUnknown {
            self.ledger.queue_check(&operation.id, self.now())?;
            self.plan.duties_changed();
        }
        Ok(())
    }
}

/// The LMS writes whose outcome is unknown, read until the LMS shows one,
/// and the assignments a settled write changed, read again
/// (`approach/lms-submission-contract`).
impl Duty for SubmissionService {
    fn name(&self) -> &'static str {
        "submission-checks"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Network
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        DateTime::from_timestamp(self.ledger.next_due()?, 0)
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            if let Err(error) = self.run_due().await {
                diagnostics::report("submissions", &error);
            }
        })
    }
}
