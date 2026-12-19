//! Writes a document that came from a cloud into this device's data. The
//! journal holds it until it is written, so an interrupted write is replayed.
use super::{
    blocking,
    error::{backup_compatibility, backup_storage},
    CloudServices, CloudSync, CloudSyncError,
};
use app_local::{backup::BackupService, store::WorkspaceChangeSource};
use serde_json::Value;

impl CloudSync {
    pub(super) async fn apply_document(
        &self,
        services: &CloudServices,
        document: &Value,
        source: WorkspaceChangeSource,
    ) -> Result<(), CloudSyncError> {
        let validated = document.clone();
        blocking(move || BackupService::validate(&validated).map_err(backup_compatibility)).await?;
        self.0.journal.change(|journal| {
            journal.pending_apply = Some(document.clone());
            Ok(())
        })?;
        self.apply_pending(services, source).await
    }

    /// Replays an apply interrupted before it was recorded as finished.
    pub(super) async fn finish_apply(
        &self,
        services: &CloudServices,
    ) -> Result<(), CloudSyncError> {
        self.apply_pending(services, WorkspaceChangeSource::CloudSync)
            .await
    }

    async fn apply_pending(
        &self,
        services: &CloudServices,
        source: WorkspaceChangeSource,
    ) -> Result<(), CloudSyncError> {
        let pending = self
            .0
            .journal
            .read(|journal| journal.pending_apply.clone())?;
        if let Some(document) = pending {
            // Pending commits from a readable older build still need applying.
            if document["schemaVersion"].as_u64().is_some_and(|schema| {
                schema < app_rules::workspace::backup::MIN_BACKUP_SCHEMA_VERSION
            }) {
                return self.0.journal.change(|journal| {
                    journal.pending_apply = None;
                    Ok(())
                });
            }
            let backup = services.backup.clone();
            blocking(move || backup.apply(&document, source).map_err(backup_storage)).await?;
            self.0.journal.change(|journal| {
                journal.pending_apply = None;
                Ok(())
            })?;
        }
        Ok(())
    }
}
