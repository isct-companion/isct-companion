//! When cloud sync runs on its own.
use super::CloudSync;
use crate::jobs::engine::{BackgroundWork, Duty};
use app_infra::http::BoxFuture;
use chrono::{DateTime, Utc};
use std::sync::{Arc, OnceLock};

/// Where Core keeps the cloud sync once a shell attaches one.
pub(crate) type CloudSlot = Arc<OnceLock<CloudSync>>;

/// Automatic cloud sync: the journal's queue and captures of local changes.
pub(crate) struct Cloud(pub(crate) CloudSlot);

impl Duty for Cloud {
    fn name(&self) -> &'static str {
        "cloud-sync"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Network
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.0.get()?.next_due()
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let Some(cloud) = self.0.get() else {
                return;
            };
            if let Err(error) = cloud.run_due().await {
                crate::diagnostics::report("cloud-sync", &error);
            }
        })
    }
    fn interrupt(&self) {
        if let Some(cloud) = self.0.get() {
            cloud.interrupt();
        }
    }
}
