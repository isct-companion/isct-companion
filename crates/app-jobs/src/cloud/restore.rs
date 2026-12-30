//! Restores a version a cloud keeps, or a backup file, and previews what that
//! would change.
use super::{
    blocking,
    document::{unreadable, DocumentError},
    error::{backup_compatibility, backup_storage},
    history::recovery_point,
    local_version, CloudServices, CloudSync, CloudSyncError, Direction, RestorePreview, SyncState,
};
use app_local::{backup::BackupService, store::WorkspaceChangeSource};
use app_rules::error::ErrorCode;
use app_rules::merge::document::{recovery_points, state_at};
use automerge::AutoCommit;
use serde_json::Value;

impl CloudSync {
    pub async fn restore(
        &self,
        services: CloudServices,
        id: String,
    ) -> Result<SyncState, CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move { service.restore_inner(&services, &id).await })
            .await?
    }

    /// What restoring the version `id` would change on this device.
    pub async fn preview_restore(
        &self,
        services: CloudServices,
        id: String,
    ) -> Result<RestorePreview, CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                let (state, head) = service.version_documents(&services, &id).await?;
                let unsaved = !service.state()?.uploaded;
                let changes = blocking(move || {
                    services
                        .backup
                        .preview(state, head)
                        .map_err(backup_compatibility)
                })
                .await?;
                Ok(RestorePreview { changes, unsaved })
            })
            .await?
    }

    /// Imports an already decoded backup file through the same path. The owned
    /// document survives caller cancellation.
    pub async fn restore_document(
        &self,
        services: CloudServices,
        document: Value,
    ) -> Result<SyncState, CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                service
                    .restore_as_edit(&services, move |backup| {
                        BackupService::validate(&document).map_err(backup_compatibility)?;
                        backup
                            .restore(&document, WorkspaceChangeSource::CloudRestore)
                            .map_err(backup_storage)
                    })
                    .await
            })
            .await?
    }

    async fn restore_inner(
        &self,
        services: &CloudServices,
        id: &str,
    ) -> Result<SyncState, CloudSyncError> {
        let (state, head) = self.version_documents(services, id).await?;
        self.restore_as_edit(services, move |backup| {
            backup
                .restore_state(state, head, WorkspaceChangeSource::CloudRestore)
                .map_err(backup_storage)
        })
        .await
    }

    /// The state the version `id` names and the copy of the cloud that keeps it.
    async fn version_documents(
        &self,
        services: &CloudServices,
        id: &str,
    ) -> Result<(AutoCommit, AutoCommit), CloudSyncError> {
        let versions = self.state()?.versions;
        let listed = versions.into_iter().find(|version| version.id == id);
        let provider = listed.ok_or(DocumentError::VersionMissing)?.provider;
        let key = recovery_point(id)
            .ok_or(DocumentError::VersionMissing)?
            .to_owned();
        let copy = self
            .remote(
                services.transport.read(provider),
                // Nothing is queued yet, so nothing retries this by itself.
                DocumentError::failed(ErrorCode::Timeout, "reading the cloud version timed out")
                    .into(),
            )
            .await?;
        let mut head = copy.ok_or(DocumentError::VersionMissing)?.document;
        blocking(move || {
            let point = recovery_points(&mut head, app_infra::clock::now())
                .map_err(unreadable)?
                .into_iter()
                .find(|point| point.id() == key)
                .ok_or(DocumentError::VersionMissing)?;
            let state = state_at(&mut head, &point.heads).map_err(unreadable)?;
            Ok((state, head))
        })
        .await
    }

    /// A restore is this device's newest edit (`DataStore::restore`). It goes
    /// up at once, as an explicit upload, and every other device merges it
    /// field by field, keeping what they changed meanwhile elsewhere.
    async fn restore_as_edit(
        &self,
        services: &CloudServices,
        restore: impl FnOnce(&BackupService) -> Result<(), CloudSyncError> + Send + 'static,
    ) -> Result<SyncState, CloudSyncError> {
        let _run = self.0.run.lock().await;
        let backup = services.backup.clone();
        blocking(move || restore(&backup)).await?;
        let restored = local_version(&services.backup).await?;
        self.0.journal.change(|journal| {
            journal.request(&restored, Direction::Upload);
            Ok(())
        })?;
        self.capture_inner(services, false).await?;
        self.publish(services)?;
        drop(_run);
        self.resume_inner(services).await
    }
}
