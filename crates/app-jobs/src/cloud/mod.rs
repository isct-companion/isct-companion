//! Own the durable cloud sync queue and provider transfers, leaving local transactions to the store.
mod apply;
mod capture;
pub mod credentials;
mod delivery;
pub mod document;
mod duty;
mod error;
pub mod google_drive;
mod history;
mod journal;
mod ports;
mod queue;
mod restore;
mod state;

pub use duty::{Cloud, CloudSlot};
pub use error::CloudSyncError;
pub use ports::{CloudFuture, CloudServices, CloudSignIn, CloudTransport};
pub use state::{
    CloudHistoryEntry, CloudProvider, CloudVersion, Delivery, DeliveryStatus, Direction,
    FormatMismatch, ProviderState, RestorePreview, SyncState, Task,
};

use app_infra::tasks::RuntimeTasks;
use app_local::backup::BackupService;
use app_rules::error::CoreFailure;
use duty::RemoteCheck;
use error::backup_storage;
use journal::{Journal, JournalStore};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Clone)]
pub struct CloudSync(Arc<Inner>);

struct Inner {
    journal: JournalStore,
    run: tokio::sync::Mutex<()>,
    tasks: RuntimeTasks,
    pass: Arc<tokio::sync::Semaphore>,
    /// The shell's providers and backup, attached once; the automatic
    /// passes the `PlanEngine` runs use them.
    services: Mutex<Option<CloudServices>>,
    /// When a capture is due: local content changed since the last one,
    /// or this run has not captured yet.
    capture_at: Mutex<Option<chrono::DateTime<chrono::Utc>>>,
    /// The OS took an automatic pass's background time back: it stops
    /// before its next delivery.
    interrupted: std::sync::atomic::AtomicBool,
    remote_check: Mutex<RemoteCheck>,
    /// Told whenever the queue or the switches moved, so the `PlanEngine`
    /// reads `next_due` again.
    on_change: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl CloudSync {
    /// Opens the sync journal at `journal`, a SQLite file.
    pub fn new(
        journal: PathBuf,
        supported: &[CloudProvider],
        authorized: &[CloudProvider],
    ) -> Result<Self, CloudSyncError> {
        Ok(Self(Arc::new(Inner {
            journal: JournalStore::open(journal, supported, authorized)?,
            run: tokio::sync::Mutex::new(()),
            tasks: RuntimeTasks::default(),
            pass: Arc::new(tokio::sync::Semaphore::new(1)),
            services: Mutex::new(None),
            capture_at: Mutex::new(Some(app_infra::clock::now())),
            interrupted: std::sync::atomic::AtomicBool::new(false),
            remote_check: Mutex::new(RemoteCheck::default()),
            on_change: std::sync::OnceLock::new(),
        })))
    }

    /// Set once, where the sync is attached to its engine.
    pub(crate) fn on_change(&self, changed: Box<dyn Fn() + Send + Sync>) {
        let _ = self.0.on_change.set(changed);
    }

    pub fn state(&self) -> Result<SyncState, CloudSyncError> {
        self.0.journal.read(Journal::public_state)
    }

    /// The shell's cloud ports, for every automatic pass.
    pub fn attach(&self, services: CloudServices) {
        if let Ok(mut slot) = self.0.services.lock() {
            *slot = Some(services);
        }
    }

    pub fn services(&self) -> Option<CloudServices> {
        self.0
            .services
            .lock()
            .ok()
            .and_then(|services| services.clone())
    }

    /// Turning Google Drive on signs in first. A failed sign-in leaves it off
    /// with the reason; a cancelled one leaves it off without one.
    pub async fn set_enabled(
        &self,
        services: CloudServices,
        provider: CloudProvider,
        enabled: bool,
        sign_in: &dyn CloudSignIn,
    ) -> Result<SyncState, CloudSyncError> {
        // Outside the task scope: a person may take minutes to sign in, and
        // shutdown has nothing to wait for in a half-finished sign-in.
        if enabled && provider == CloudProvider::GoogleDrive && !sign_in.signed_in(provider)? {
            if let Err(error) = sign_in.sign_in(provider).await {
                let reason = (!matches!(error, CloudSyncError::Cancelled))
                    .then(|| CoreFailure::report(&error));
                return self
                    .provider_result(services, provider, false, reason)
                    .await;
            }
        }
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                service
                    .set_enabled_inner(&services, provider, enabled)
                    .await
            })
            .await?
    }

    pub async fn set_automatic(
        &self,
        services: CloudServices,
        automatic: bool,
    ) -> Result<SyncState, CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                service.0.journal.change(|journal| {
                    journal.state.automatic = automatic;
                    journal.observed.clear();
                    Ok(())
                })?;
                service.capture_inner(&services, true).await?;
                // Content already uploaded queues nothing, yet the checks
                // for other devices' changes start or stop here.
                service.due_changed();
                service.state()
            })
            .await?
    }

    pub async fn sync(
        &self,
        services: CloudServices,
        direction: Direction,
    ) -> Result<SyncState, CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                let document = snapshot(&services.backup).await?;
                service.0.journal.change(|journal| {
                    for job in &mut journal.jobs {
                        for delivery in &mut job.task.deliveries {
                            delivery.retry_at = 0;
                        }
                    }
                    journal.request(document, direction)
                })?;
                service.publish(&services)?;
                service.resume_inner(&services).await
            })
            .await?
    }

    /// Finishes a restore already begun, then turns every cloud and the
    /// automatic sync off and forgets what was synced during a reset.
    pub async fn prepare_reset(&self, services: CloudServices) -> Result<(), CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move { service.prepare_reset_inner(&services).await })
            .await?
    }

    pub async fn shutdown(&self) {
        self.0.tasks.close();
        self.0.tasks.wait().await;
        if let Ok(mut services) = self.0.services.lock() {
            *services = None;
        }
        let _ = self.0.journal.change(|journal| {
            journal.recover();
            Ok(())
        });
    }

    // Events are hints; the UI re-reads `cloud_state`, and the sink
    // reports its own delivery failures.
    fn publish(&self, services: &CloudServices) -> Result<(), CloudSyncError> {
        let state = self.state()?;
        (services.events)(state);
        self.due_changed();
        Ok(())
    }

    fn due_changed(&self) {
        if let Some(changed) = self.0.on_change.get() {
            changed();
        }
    }

    async fn provider_result(
        &self,
        services: CloudServices,
        provider: CloudProvider,
        enabled: bool,
        failure: Option<CoreFailure>,
    ) -> Result<SyncState, CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            // The journal serializes this change; an in-flight queue pass
            // must not delay reporting a failed connection.
            .run(
                async move { service.provider_result_inner(&services, provider, enabled, failure) },
            )
            .await?
    }

    fn provider_result_inner(
        &self,
        services: &CloudServices,
        provider: CloudProvider,
        enabled: bool,
        failure: Option<CoreFailure>,
    ) -> Result<SyncState, CloudSyncError> {
        self.0.journal.change(|journal| {
            let row = journal
                .state
                .providers
                .iter_mut()
                .find(|row| row.provider == provider)
                .ok_or(CloudSyncError::UnsupportedProvider)?;
            row.enabled = enabled;
            row.failure = failure;
            Ok(())
        })?;
        self.publish(services)?;
        self.state()
    }

    async fn set_enabled_inner(
        &self,
        services: &CloudServices,
        provider: CloudProvider,
        enabled: bool,
    ) -> Result<SyncState, CloudSyncError> {
        if !self
            .state()?
            .providers
            .iter()
            .any(|row| row.provider == provider)
        {
            return Err(CloudSyncError::UnsupportedProvider);
        }
        let _run = self.0.run.lock().await;
        if !enabled {
            services.transport.disconnect(provider)?;
        }
        self.0.journal.change(|journal| {
            if !enabled {
                journal
                    .state
                    .versions
                    .retain(|version| version.provider != provider);
                for job in &mut journal.jobs {
                    job.task
                        .deliveries
                        .retain(|delivery| delivery.provider != provider);
                }
            }
            let row = journal
                .state
                .providers
                .iter_mut()
                .find(|row| row.provider == provider)
                .ok_or(CloudSyncError::UnsupportedProvider)?;
            if enabled && !row.enabled {
                // Turning a provider on is its first copy from this device:
                // the merged data goes up without waiting out the hour.
                journal
                    .uploaded_at
                    .insert(provider, chrono::DateTime::UNIX_EPOCH.to_rfc3339());
                // Someone who turns a cloud on expects it to sync. iCloud
                // starts enabled on its own, so it alone starts nothing.
                journal.state.automatic = true;
            }
            row.enabled = enabled;
            row.failure = None;
            Ok(())
        })?;
        if enabled && self.state()?.automatic {
            let document = snapshot(&services.backup).await?;
            self.0
                .journal
                .change(|journal| journal.enqueue(document, Direction::Upload))?;
        }
        self.publish(services)?;
        self.state()
    }

    async fn prepare_reset_inner(&self, services: &CloudServices) -> Result<(), CloudSyncError> {
        let _run = self.0.run.lock().await;
        self.finish_apply(services).await?;
        self.0.journal.change(|journal| {
            journal.state.automatic = false;
            journal.state.syncing = false;
            journal.jobs.clear();
            journal.state.versions.clear();
            journal.observed.clear();
            for provider in &mut journal.state.providers {
                provider.enabled = false;
                provider.synced_version = None;
                provider.failure = None;
                provider.last_synced_at = None;
            }
            Ok(())
        })?;
        self.publish(services)
    }
}

async fn snapshot(backup: &BackupService) -> Result<Value, CloudSyncError> {
    let backup = backup.clone();
    blocking(move || backup.snapshot().map_err(backup_storage)).await
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CloudSyncError> + Send + 'static,
) -> Result<T, CloudSyncError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| CloudSyncError::StorageTask(error.into()))?
}

#[cfg(test)]
#[path = "../tests/jobs__cloud.rs"]
mod tests;
