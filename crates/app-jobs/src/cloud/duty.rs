//! When cloud sync runs on its own, and what one pass does: ask the clouds for
//! other devices' changes when that is due, then work through the queue.
use super::{
    queue::queue_due, snapshot, CloudServices, CloudSync, CloudSyncError, Direction, SyncState,
};
use crate::engine::{BackgroundWork, Duty};
use app_infra::http::BoxFuture;
use chrono::{DateTime, Utc};
use std::sync::{Arc, OnceLock};

/// Automatic mode asks every provider for other devices' changes at launch,
/// at most this often while the app stays open, and on a return to front
/// that comes at least `FOREGROUND_CHECK_SPACING` after the last check.
const REMOTE_CHECK_INTERVAL: chrono::Duration = chrono::Duration::hours(1);
const FOREGROUND_CHECK_SPACING: chrono::Duration = chrono::Duration::minutes(5);

/// Where Core keeps the cloud sync once a shell attaches one.
pub type CloudSlot = Arc<OnceLock<CloudSync>>;

/// Automatic cloud sync: the journal's queue and captures of local changes.
pub struct Cloud(pub CloudSlot);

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
                app_infra::diagnostics::report("cloud-sync", &error);
            }
        })
    }
    fn interrupt(&self) {
        if let Some(cloud) = self.0.get() {
            cloud.interrupt();
        }
    }
}

impl CloudSync {
    /// When the next automatic pass is due: at once after a local change,
    /// else at the earliest retry, hourly upload or check for other
    /// devices' changes. `None` without ports, or once stopped.
    pub fn next_due(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        if self.0.tasks.is_closed() {
            return None;
        }
        self.services()?;
        let now = app_infra::clock::now();
        if let Some(at) = self.0.capture_at.lock().ok().and_then(|at| *at) {
            return Some(at);
        }
        let queue = self
            .0
            .journal
            .read(|journal| queue_due(journal, now))
            .ok()
            .flatten();
        let automatic = self.state().map(|state| state.automatic).unwrap_or(false);
        let remote = automatic
            .then(|| {
                self.0
                    .remote_check
                    .lock()
                    .ok()
                    .map(|check| match check.last {
                        None => now,
                        Some(last) if check.foreground => last + FOREGROUND_CHECK_SPACING,
                        Some(last) => last + REMOTE_CHECK_INTERVAL,
                    })
            })
            .flatten();
        [queue, remote].into_iter().flatten().min()
    }

    /// One automatic pass: the queue, then a capture when local content
    /// changed. Overlapping passes coalesce.
    pub async fn run_due(&self) -> Result<(), CloudSyncError> {
        let Some(services) = self.services() else {
            return Ok(());
        };
        let Ok(_permit) = self.0.pass.clone().try_acquire_owned() else {
            return Ok(());
        };
        self.0
            .interrupted
            .store(false, std::sync::atomic::Ordering::Release);
        let service = self.clone();
        let ran = self
            .0
            .tasks
            .run(async move {
                if let Err(error) = service.resume_inner(&services).await {
                    app_infra::diagnostics::report("cloud-sync", &error);
                }
                let now = app_infra::clock::now();
                let due = service
                    .0
                    .capture_at
                    .lock()
                    .ok()
                    .and_then(|mut at| at.take_if(|at| *at <= now))
                    .is_some();
                if due && !service.0.tasks.is_closed() {
                    if let Err(error) = service.capture_inner(&services, true).await {
                        // Tried again on a later pass.
                        service.request_capture();
                        return Err(error);
                    }
                }
                Ok(())
            })
            .await
            .map_err(CloudSyncError::from);
        // An interrupt ends this pass only; manual syncs run on.
        self.0
            .interrupted
            .store(false, std::sync::atomic::Ordering::Release);
        ran?
    }

    /// Stops the automatic pass that runs before its next delivery; the
    /// queue keeps what is left (`Duty::interrupt`).
    pub(super) fn interrupt(&self) {
        self.0
            .interrupted
            .store(true, std::sync::atomic::Ordering::Release);
    }

    /// Replay pending work after startup or a native lifecycle wake. A wake
    /// also makes the next automatic pass check the clouds, at most once
    /// every five minutes.
    pub async fn resume(&self, services: CloudServices) -> Result<SyncState, CloudSyncError> {
        if let Ok(mut check) = self.0.remote_check.lock() {
            check.foreground = true;
        }
        let service = self.clone();
        self.0
            .tasks
            .run(async move { service.resume_inner(&services).await })
            .await?
    }

    pub(super) async fn resume_inner(
        &self,
        services: &CloudServices,
    ) -> Result<SyncState, CloudSyncError> {
        if self.0.tasks.is_closed() {
            return Err(CloudSyncError::Stopped);
        }
        let Ok(_run) = self.0.run.try_lock() else {
            return self.state();
        };
        let before = self.state()?;
        // Uploads reconcile only when this device changes something, so
        // without this a device that is only read never sees another's edits,
        // and a device with two providers relays only when it is edited.
        if before.automatic && self.remote_check_due()? {
            let document = snapshot(&services.backup).await?;
            self.0
                .journal
                .change(|journal| journal.enqueue(document, Direction::Pull))?;
        }
        let worker = self.clone();
        let worker_services = services.clone();
        let result =
            match tokio::spawn(async move { worker.run_queue(&worker_services).await }).await {
                Ok(result) => result,
                Err(error) => Err(CloudSyncError::Task(error.into())),
            };
        let settled = self.0.journal.change(|journal| {
            journal.recover();
            Ok(())
        });
        // An idle pass writes nothing (no-op journal changes are skipped) and
        // publishes nothing; work in the pass already published its steps.
        let after = self.state()?;
        if settled.is_ok() && after != before {
            let _ = self.publish(services);
        }
        result?;
        settled?;
        Ok(after)
    }

    fn remote_check_due(&self) -> Result<bool, CloudSyncError> {
        let mut check = self
            .0
            .remote_check
            .lock()
            .map_err(|_| CloudSyncError::Storage("Sync clock unavailable".into()))?;
        let now = app_infra::clock::now();
        let due = check.last.is_none_or(|last| {
            let elapsed = now.signed_duration_since(last);
            elapsed >= REMOTE_CHECK_INTERVAL
                || (check.foreground && elapsed >= FOREGROUND_CHECK_SPACING)
        });
        check.foreground = false;
        if due {
            check.last = Some(now);
        }
        Ok(due)
    }
}

/// When this process last asked the clouds for other devices' changes, and
/// whether the shell has reported a return to front since.
#[derive(Default)]
pub(super) struct RemoteCheck {
    pub(super) last: Option<chrono::DateTime<chrono::Utc>>,
    foreground: bool,
}
