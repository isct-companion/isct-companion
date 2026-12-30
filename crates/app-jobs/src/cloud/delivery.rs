//! One delivery: the exchange of the person's document with one provider, and
//! what the journal keeps of its outcome.
use super::{
    blocking,
    error::backup_storage,
    history::versions,
    journal::{delivery_mut, Job},
    snapshot, CloudFuture, CloudProvider, CloudServices, CloudSync, CloudSyncError, DeliveryStatus,
    Direction, Task,
};
use app_local::store::WorkspaceChangeSource;
use app_rules::{error::CoreFailure, merge::document::version};
use automerge::AutoCommit;
use std::time::Duration;

const REMOTE_TIMEOUT: Duration = Duration::from_secs(45);

impl CloudSync {
    /// The exchange of the person's document with `provider`, and what the
    /// cloud keeps after it.
    pub(super) async fn deliver(
        &self,
        services: &CloudServices,
        job: &Job,
        provider: CloudProvider,
    ) -> Result<Option<AutoCommit>, CloudSyncError> {
        let pulled = match job.task.direction {
            Direction::Upload => None,
            Direction::Pull => {
                let read = services.transport.read(provider);
                match self.remote(read, CloudSyncError::Interrupted).await? {
                    None if job.manual => return Err(CloudSyncError::NoCopy),
                    None => return Ok(None),
                    Some(copy) => Some(copy),
                }
            }
        };
        let document = match pulled {
            Some(copy) if copy.current => copy.document,
            _ => {
                let local = snapshot(&services.backup).await?;
                let backup = services.backup.clone();
                let device = blocking(move || backup.device_id().map_err(backup_storage)).await?;
                self.remote(
                    services.transport.push(provider, local, &device),
                    CloudSyncError::Interrupted,
                )
                .await?
            }
        };
        // One transaction, which keeps edits made while the provider was in
        // flight. Interrupted, the next sync reads the cloud again.
        let backup = services.backup.clone();
        let document = blocking(move || {
            let mut received = document;
            backup
                .merge(&mut received, WorkspaceChangeSource::CloudSync)
                .map_err(backup_storage)?;
            Ok(received)
        })
        .await?;
        self.capture_inner(services, false).await?;
        Ok(Some(document))
    }

    /// `Ok(None)`: an automatic pull found no cloud copy, which is not a failure.
    pub(super) fn record_delivery(
        &self,
        task: &Task,
        provider: CloudProvider,
        result: &mut Result<Option<AutoCommit>, CloudSyncError>,
    ) -> Result<(), CloudSyncError> {
        let result = match result {
            Ok(Some(copy)) => versions(provider, copy).map(|listed| Some((version(copy), listed))),
            Ok(None) => Ok(None),
            Err(error) => Err(error.clone()),
        };
        let task = task.id.as_str();
        match &result {
            Ok(_) => app_infra::diagnostics::info(
                "cloud-sync",
                &format!("{provider:?} confirmed task {task}"),
            ),
            Err(error) => app_infra::diagnostics::report(
                "cloud-sync",
                &format!("{provider:?} task {task}: {error}"),
            ),
        }
        self.0.journal.change(|journal| {
            journal.state.syncing = false;
            let delivery = delivery_mut(journal, task, provider)?;
            match &result {
                Ok(_) => {
                    delivery.status = DeliveryStatus::Completed;
                    delivery.failure = None;
                }
                Err(CloudSyncError::Stopped) => {
                    delivery.status = DeliveryStatus::Pending;
                    delivery.failure = None;
                    delivery.retry_at = 0;
                }
                // Answered: a retry cannot help, so the provider waits for
                // the app to be updated (`blocked`).
                Err(error @ CloudSyncError::NewerFormat(_)) => {
                    delivery.status = DeliveryStatus::Completed;
                    delivery.failure = Some(CoreFailure::of(error));
                }
                Err(error) => {
                    delivery.status = DeliveryStatus::Pending;
                    delivery.failure = Some(CoreFailure::of(error));
                    let delay = app_rules::freshness::backoff::delay(
                        30,
                        2,
                        240,
                        delivery.attempts.saturating_sub(1),
                    );
                    delivery.retry_at = app_infra::clock::now().timestamp() + delay;
                }
            }
            let provider_state = journal
                .state
                .providers
                .iter_mut()
                .find(|state| state.provider == provider)
                .ok_or(CloudSyncError::UnsupportedProvider)?;
            match result {
                Ok(None) => {}
                Ok(Some((synced, listed))) => {
                    let now = app_infra::clock::now().to_rfc3339();
                    provider_state.failure = None;
                    provider_state.blocked = None;
                    provider_state.last_synced_at = Some(now);
                    provider_state.synced_version = Some(synced);
                    journal
                        .state
                        .versions
                        .retain(|version| version.provider != provider);
                    journal.state.versions.extend(listed);
                }
                Err(CloudSyncError::Stopped) => {}
                Err(error) => {
                    provider_state.failure = Some(CoreFailure::of(&error));
                    if let CloudSyncError::NewerFormat(mismatch) = error {
                        provider_state.blocked = Some(mismatch);
                    }
                }
            }
            Ok(())
        })
    }

    pub(super) async fn remote<T>(
        &self,
        work: CloudFuture<'_, T>,
        timeout_error: CloudSyncError,
    ) -> Result<T, CloudSyncError> {
        tokio::select! {
            _ = self.0.tasks.closed() => Err(CloudSyncError::Stopped),
            result = tokio::time::timeout(REMOTE_TIMEOUT, work) => {
                result.unwrap_or(Err(timeout_error))
            }
        }
    }
}
