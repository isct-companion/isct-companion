//! One delivery: the exchange of the person's document with one provider, and
//! what the journal keeps of its outcome.
use super::{
    blocking, error::backup_storage, history::versions, journal::Job, snapshot, CloudFuture,
    CloudProvider, CloudServices, CloudSync, CloudSyncError, CloudVersion, Direction, Task,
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
        let document = match job.task.direction {
            Direction::Upload => self.push(services, provider).await?,
            Direction::Pull => {
                let read = services.transport.read(provider);
                match self.remote(read, CloudSyncError::Interrupted).await? {
                    Some(copy) if copy.current => copy.document,
                    Some(_) => self.push(services, provider).await?,
                    None if job.manual => return Err(CloudSyncError::NoCopy),
                    None => return Ok(None),
                }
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

    /// Merges this device's document into what `provider` keeps, and answers
    /// with what it keeps then.
    async fn push(
        &self,
        services: &CloudServices,
        provider: CloudProvider,
    ) -> Result<AutoCommit, CloudSyncError> {
        let local = snapshot(&services.backup).await?;
        let backup = services.backup.clone();
        let device = blocking(move || backup.device_id().map_err(backup_storage)).await?;

        let push = services.transport.push(provider, local, &device);
        self.remote(push, CloudSyncError::Interrupted).await
    }

    /// Keeps what came of a delivery. `Ok(None)`: an automatic pull found no
    /// cloud copy, which is not a failure.
    pub(super) fn record_delivery(
        &self,
        task: &Task,
        provider: CloudProvider,
        result: &mut Result<Option<AutoCommit>, CloudSyncError>,
    ) -> Result<(), CloudSyncError> {
        let task = task.id.as_str();
        let synced = match result {
            Ok(Some(copy)) => Synced::read(provider, copy).map(Some),
            Ok(None) => Ok(None),
            Err(error) => Err(error.clone()),
        };
        match &synced {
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
            journal
                .delivery_mut(task, provider)?
                .settle(synced.as_ref().err());

            let row = journal.state.provider_mut(provider)?;
            match synced {
                Ok(None) | Err(CloudSyncError::Stopped) => {}
                Ok(Some(synced)) => {
                    row.failure = None;
                    row.blocked = None;
                    row.last_synced_at = Some(app_infra::clock::now().to_rfc3339());
                    row.synced_version = Some(synced.version);
                    journal
                        .state
                        .versions
                        .retain(|version| version.provider != provider);
                    journal.state.versions.extend(synced.listed);
                }
                Err(error) => {
                    row.failure = Some(CoreFailure::of(&error));
                    if let CloudSyncError::NewerFormat(mismatch) = error {
                        row.blocked = Some(mismatch);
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

/// What the journal keeps of the copy a cloud holds after a delivery.
struct Synced {
    version: String,
    /// The copy's recovery points, for the restore list.
    listed: Vec<CloudVersion>,
}

impl Synced {
    fn read(provider: CloudProvider, copy: &mut AutoCommit) -> Result<Self, CloudSyncError> {
        let listed = versions(provider, copy)?;
        Ok(Self { version: version(copy), listed })
    }
}
