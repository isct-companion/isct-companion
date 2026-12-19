//! When an LMS write whose outcome is unknown is read again.
use super::SubmissionService;
use app_infra::{diagnostics, http::BoxFuture};
use app_jobs::engine::{BackgroundWork, Duty};
use chrono::{DateTime, Utc};
use std::sync::Arc;

/// The LMS writes whose outcome is unknown, read until the LMS shows one,
/// and the assignments a settled write changed, read again
/// (`approach/lms-submission-contract`).
pub(crate) struct SubmissionChecks(pub(crate) SubmissionService);

impl Duty for SubmissionChecks {
    fn name(&self) -> &'static str {
        "submission-checks"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Network
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.0.next_due()
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            if let Err(error) = self.0.run_due().await {
                diagnostics::report("submissions", &error);
            }
        })
    }
}
