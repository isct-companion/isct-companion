//! When reminders are delivered; which and how is `crate::schedule`'s.
use super::engine::{BackgroundWork, Duty};
use crate::schedule::ReminderService;
use app_infra::http::BoxFuture;
use chrono::{DateTime, Utc};
use std::sync::Arc;

/// Reminders through the shell's notification port.
pub(crate) struct Reminders(pub(crate) ReminderService);

impl Duty for Reminders {
    fn name(&self) -> &'static str {
        "reminders"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Local
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.0.next_due()
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            #[cfg(feature = "mobile-reminders")]
            if let Some(port) = self.0.mobile_port() {
                if let Err(error) = self.0.reconcile_mobile(port).await {
                    crate::diagnostics::report("reminders", &error);
                }
                return;
            }
            let Some(sink) = self.0.sink() else {
                return;
            };
            if let Err(error) = self
                .0
                .deliver_due(sink, app_infra::clock::now().fixed_offset())
                .await
            {
                crate::diagnostics::report("reminders", &error);
            }
        })
    }
}
