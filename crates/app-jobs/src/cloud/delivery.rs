//! One delivery: the exchange of a task's document with one provider, and what
//! the journal keeps of its outcome.
use super::{
    blocking,
    error::backup_storage,
    journal::{delivery_mut, version, Job},
    snapshot, CloudFuture, CloudProvider, CloudServices, CloudSync, CloudSyncError, CloudVersion,
    DeliveryStatus, Direction, Task,
};
use app_local::store::WorkspaceChangeSource;
use app_rules::{error::CoreFailure, merge::cloud};
use serde_json::Value;
use std::time::Duration;

const REMOTE_TIMEOUT: Duration = Duration::from_secs(45);

impl CloudSync {
    pub(super) async fn deliver(
        &self,
        services: &CloudServices,
        job: &Job,
        provider: CloudProvider,
    ) -> Result<Option<(Value, Vec<CloudVersion>)>, CloudSyncError> {
        // An older build's copy is replaced at once by this device's data,
        // which counts as current, whichever way the job was going.
        let (remote, outdated) = match self
            .remote(
                services.transport.read_workspace(provider),
                CloudSyncError::Interrupted,
            )
            .await
        {
            Err(CloudSyncError::OlderFormat) => (None, true),
            read => (read?, false),
        };
        // A pull that finds nothing names no workspace.
        if job.task.direction == Direction::Pull && remote.is_none() && !outdated {
            return if job.manual {
                Err(CloudSyncError::NoCopy)
            } else {
                Ok(None)
            };
        }
        let migrate = remote
            .as_ref()
            .and_then(|document| document["schemaVersion"].as_u64())
            .is_some_and(|schema| schema < app_rules::workspace::backup::BACKUP_SCHEMA_VERSION);
        if let Some(document) = remote.as_ref().filter(|_| migrate) {
            self.apply_document(services, document, WorkspaceChangeSource::CloudSync)
                .await?;
        }
        let document = if job.task.direction == Direction::Upload || outdated || migrate {
            let source = if outdated || migrate {
                snapshot(&services.backup).await?
            } else {
                job.document.clone()
            };
            let backup = services.backup.clone();
            let device = blocking(move || backup.device_id().map_err(backup_storage)).await?;
            self.remote(
                services
                    .transport
                    .merge_and_push(provider, &source, &device),
                CloudSyncError::Interrupted,
            )
            .await?
        } else {
            remote.ok_or(CloudSyncError::NoCopy)?
        };
        // Re-read after every remote await. Applying a stale snapshot must not
        // overwrite local edits made while the provider was in flight.
        let latest = snapshot(&services.backup).await?;
        let merged = cloud::merge(&latest, &document);
        self.apply_document(services, &merged, WorkspaceChangeSource::CloudSync)
            .await?;
        self.capture_inner(services, false).await?;
        // History is auxiliary metadata. A failed history listing must not
        // turn an already committed cloud write into another upload attempt.
        let versions = match self
            .remote(
                services.transport.versions(provider),
                CloudSyncError::Interrupted,
            )
            .await
        {
            Ok(versions) => versions,
            Err(error) => {
                app_infra::diagnostics::report("cloud-history", &format!("{provider:?}: {error}"));
                self.state()?
                    .versions
                    .into_iter()
                    .filter(|version| version.provider == provider)
                    .collect()
            }
        };
        Ok(Some((document, versions)))
    }

    /// `Ok(None)`: an automatic pull found no cloud copy, which is not a failure.
    pub(super) fn record_delivery(
        &self,
        task: &Task,
        provider: CloudProvider,
        result: Result<Option<(Value, Vec<CloudVersion>)>, CloudSyncError>,
    ) -> Result<(), CloudSyncError> {
        let direction = task.direction;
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
                Ok(Some((document, versions))) => {
                    let now = app_infra::clock::now().to_rfc3339();
                    if direction == Direction::Upload {
                        journal.uploaded_at.insert(provider, now.clone());
                    }
                    provider_state.failure = None;
                    provider_state.blocked = None;
                    provider_state.last_synced_at = Some(now);
                    provider_state.synced_version = Some(version(&document)?);
                    journal
                        .state
                        .versions
                        .retain(|version| version.provider != provider);
                    journal.state.versions.extend(versions);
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
