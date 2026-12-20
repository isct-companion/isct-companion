//! When reminders are delivered; the service owns delivery.
use super::ReminderService;
use crate::engine::{BackgroundWork, Duty};
use app_infra::http::BoxFuture;
use chrono::{DateTime, Utc};
use std::sync::Arc;

/// Reminders through the shell's notification port.
impl Duty for ReminderService {
    fn name(&self) -> &'static str {
        "reminders"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Local
    }
    /// When the next pass is due. `None` without a notification port.
    fn next_due(&self) -> Option<DateTime<Utc>> {
        #[cfg(not(feature = "mobile-reminders"))]
        self.sink()?;
        #[cfg(feature = "mobile-reminders")]
        if self.sink().is_none() && self.mobile_port().is_none() {
            return None;
        }
        Some(
            self.0
                .next
                .lock()
                .ok()
                .and_then(|next| *next)
                .unwrap_or_else(app_infra::clock::now),
        )
    }

    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            #[cfg(feature = "mobile-reminders")]
            if let Some(port) = self.mobile_port() {
                if let Err(error) = self.reconcile_mobile(port).await {
                    app_infra::diagnostics::report("reminders", &error);
                }
                return;
            }
            let Some(sink) = self.sink() else {
                return;
            };
            if let Err(error) = self
                .deliver_due(sink, app_infra::clock::now().fixed_offset())
                .await
            {
                app_infra::diagnostics::report("reminders", &error);
            }
        })
    }
}
