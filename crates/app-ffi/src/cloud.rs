//! Cloud sync and backup files of the person's own records.
use crate::{
    json::{project, project_input},
    ports::DriveSignIn,
    session::unavailable,
    types::{CloudProvider, Direction, ErrorCode, RestorePreview, SyncState},
    SdkError, Session,
};

#[uniffi::export]
impl Session {
    pub async fn cloud_state(&self) -> Result<SyncState, SdkError> {
        self.run_blocking(|inner| {
            let (sync, _) = inner.cloud()?;
            project(sync.state()?)
        })
        .await
    }

    pub async fn sync_cloud(&self, direction: Direction) -> Result<SyncState, SdkError> {
        self.run(move |inner| async move {
            let (sync, services) = inner.cloud()?;
            let direction = project_input(direction)?;
            project(sync.sync(services.clone(), direction).await?)
        })
        .await
    }

    /// Core signs in to Drive before turning it on (a web session on iOS,
    /// the account prompt on Android).
    pub async fn set_cloud_enabled(
        &self,
        provider: CloudProvider,
        enabled: bool,
    ) -> Result<SyncState, SdkError> {
        self.run(move |inner| async move {
            let (sync, services) = inner.cloud()?;
            if enabled && matches!(provider, CloudProvider::GoogleDrive) && inner.drive.is_none() {
                return Err(unavailable("Google Drive"));
            }
            let provider = project_input(provider)?;
            let sign_in = DriveSignIn(inner.drive.as_ref(), &inner.closed);
            let state = sync.set_enabled(services.clone(), provider, enabled, &sign_in);
            project(state.await?)
        })
        .await
    }

    pub async fn set_cloud_automatic(&self, enabled: bool) -> Result<SyncState, SdkError> {
        self.run(move |inner| async move {
            let (sync, services) = inner.cloud()?;
            project(sync.set_automatic(services.clone(), enabled).await?)
        })
        .await
    }

    /// What `restore_cloud` would change on this device; changes nothing.
    pub async fn preview_cloud_restore(&self, id: String) -> Result<RestorePreview, SdkError> {
        self.run(move |inner| async move {
            let (sync, services) = inner.cloud()?;
            project(sync.preview_restore(services.clone(), id).await?)
        })
        .await
    }

    pub async fn restore_cloud(&self, id: String) -> Result<SyncState, SdkError> {
        self.run(move |inner| async move {
            let (sync, services) = inner.cloud()?;
            project(sync.restore(services.clone(), id).await?)
        })
        .await
    }

    /// The person's own records as the text of a backup file.
    pub async fn export_backup(&self) -> Result<String, SdkError> {
        self.run_blocking(|inner| Ok(inner.backup.export()?)).await
    }

    /// Import a backup file: Core writes it as this device's newest edits and
    /// uploads it to every enabled cloud, where other devices merge it.
    pub async fn import_backup(&self, document: String) -> Result<(), SdkError> {
        self.run(move |inner| async move {
            // A truncated file must get the same typed error as an invalid
            // backup. UniFFI's argument conversion cannot report that code.
            let value = serde_json::from_str(&document)
                .map_err(|error| SdkError::new(ErrorCode::CloudFormat, error))?;
            let services = inner.sync_services.clone();
            inner.sync.restore_document(services, value).await?;
            Ok(())
        })
        .await
    }
}
