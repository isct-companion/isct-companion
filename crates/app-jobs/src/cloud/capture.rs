//! Captures this device's changes: what the journal has not seen goes into it,
//! and in automatic mode into its queue.
use super::{
    blocking, error::backup_storage, journal::version, CloudServices, CloudSync, CloudSyncError,
};
use app_local::backup::BackupService;

/// How long after a local change its capture waits for more.
const CAPTURE_DELAY: chrono::Duration = chrono::Duration::seconds(5);

impl CloudSync {
    pub async fn changed(&self, services: CloudServices) -> Result<(), CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move { service.capture_inner(&services, true).await })
            .await?
    }

    /// PlanEngine owns the timer. Every save restarts the quiet period.
    pub(crate) fn request_capture(&self) {
        if let Ok(mut at) = self.0.capture_at.lock() {
            *at = Some(app_infra::clock::now() + CAPTURE_DELAY);
        }
    }

    pub(super) fn capture_at(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.0.capture_at.lock().ok().and_then(|at| *at)
    }

    pub(super) async fn capture_inner(
        &self,
        services: &CloudServices,
        schedule: bool,
    ) -> Result<(), CloudSyncError> {
        let service = self.clone();
        let backup = services.backup.clone();
        let changed = blocking(move || service.capture_blocking(&backup, schedule)).await?;
        if changed {
            self.publish(services)?;
        }
        Ok(())
    }

    fn capture_blocking(
        &self,
        backup: &BackupService,
        schedule: bool,
    ) -> Result<bool, CloudSyncError> {
        if self
            .0
            .journal
            .read(|journal| journal.pending_apply.is_some())?
        {
            return Ok(false);
        }
        let document = backup.snapshot().map_err(backup_storage)?;
        let current = version(&document)?;
        if self.0.journal.read(|journal| journal.observed == current)? {
            return Ok(false);
        }
        self.0.journal.change(|journal| {
            if journal.pending_apply.is_some() {
                Ok(false)
            } else {
                journal.observe(document, schedule)
            }
        })
    }
}
