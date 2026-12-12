use crate::{
    cloud::{CloudProvider, DesktopCloudService},
    cloud_sync, data, require_local_main,
    secrets::OsSecretVault,
};
use crate::{coded, CommandError};
use app_core::cloud_credentials::CredentialBackupState;
use app_core::cloud_sync::{CloudFuture, CloudSignIn, CloudSyncError};
use app_core::oauth::{BrowserCallback, NativeBrowserAuth, OAuthError};
use tauri::Manager;
use tauri_plugin_opener::OpenerExt;

pub(crate) struct SystemBrowser(pub tauri::AppHandle);

impl NativeBrowserAuth for SystemBrowser {
    fn authenticate<'a>(
        &'a self,
        url: &'a url::Url,
        _: BrowserCallback,
    ) -> app_core::net::BoxFuture<'a, Result<(), OAuthError>> {
        Box::pin(async move {
            self.0
                .opener()
                .open_url(url.as_str(), None::<&str>)
                .map_err(|_| OAuthError::Browser)
        })
    }
}

/// The Drive sign-in Core asks for before turning Drive on: the system
/// browser, returning to a loopback redirect.
struct DesktopSignIn(tauri::AppHandle);

impl CloudSignIn for DesktopSignIn {
    fn signed_in(&self, _: CloudProvider) -> Result<bool, CloudSyncError> {
        self.0
            .state::<DesktopCloudService<OsSecretVault>>()
            .drive_signed_in()
            .map_err(|error| CloudSyncError::Transport(error.to_string()))
    }

    fn sign_in(&self, _: CloudProvider) -> CloudFuture<'_, ()> {
        Box::pin(async move {
            let app = &self.0;
            let workspace = app
                .state::<data::DataStore>()
                .load_fields(&[])
                .map_err(|error| CloudSyncError::Storage(error.to_string()))?;
            let override_id = workspace
                .pointer("/settings/cloud/clientId")
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.is_empty());
            app.state::<DesktopCloudService<OsSecretVault>>()
                .connect(override_id, &SystemBrowser(app.clone()))
                .await
        })
    }
}

#[tauri::command]
pub(crate) async fn cloud_lifecycle(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    kind: String,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    if matches!(kind.as_str(), "foreground" | "background") {
        cloud_sync::CloudSync::changed(&app).await;
        app.state::<cloud_sync::CloudSync>().resume(&app).await?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn cloud_sync_state(
    webview: tauri::Webview,
    sync: tauri::State<'_, cloud_sync::CloudSync>,
) -> Result<cloud_sync::SyncState, CommandError> {
    require_local_main(&webview)?;
    sync.state()
}

#[tauri::command]
pub(crate) async fn sync_cloud_now(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    direction: cloud_sync::Direction,
) -> Result<cloud_sync::SyncState, CommandError> {
    require_local_main(&webview)?;
    app.state::<cloud_sync::CloudSync>()
        .sync(&app, direction)
        .await
}

#[tauri::command]
pub(crate) async fn set_cloud_sync_automatic(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    automatic: bool,
) -> Result<cloud_sync::SyncState, CommandError> {
    require_local_main(&webview)?;
    app.state::<cloud_sync::CloudSync>()
        .set_automatic(&app, automatic)
        .await
}

/// What restoring the version would change here; changes nothing.
#[tauri::command]
pub(crate) async fn preview_cloud_restore(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    id: String,
) -> Result<app_core::cloud_sync::RestorePreview, CommandError> {
    require_local_main(&webview)?;
    app.state::<cloud_sync::CloudSync>()
        .preview_restore(&app, id)
        .await
}

#[tauri::command]
pub(crate) async fn restore_cloud_version(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    id: String,
) -> Result<cloud_sync::SyncState, CommandError> {
    require_local_main(&webview)?;
    app.state::<cloud_sync::CloudSync>()
        .restore(&app, &id)
        .await
}

#[tauri::command]
pub(crate) async fn set_cloud_sync_provider(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    provider: CloudProvider,
    enabled: bool,
) -> Result<cloud_sync::SyncState, CommandError> {
    require_local_main(&webview)?;
    app.state::<cloud_sync::CloudSync>()
        .set_provider(&app, provider, enabled, &DesktopSignIn(app.clone()))
        .await?;
    cloud_sync::CloudSync::changed(&app).await;
    app.state::<cloud_sync::CloudSync>().state()
}

#[tauri::command]
pub(crate) async fn cloud_credential_sync_state(
    webview: tauri::Webview,
    service: tauri::State<'_, DesktopCloudService<OsSecretVault>>,
) -> Result<CredentialBackupState, CommandError> {
    require_local_main(&webview)?;
    service.credential_backup().state().await.map_err(coded)
}

/// Restores an existing copy with `password`; without one, uploads this
/// device's logins under `password`, a new one.
#[tauri::command]
pub(crate) async fn enable_cloud_credential_sync(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    service: tauri::State<'_, DesktopCloudService<OsSecretVault>>,
    password: String,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    let core = crate::core_ports::core(&app);
    // A restored credential file reaches sync through the sessions' own
    // credential signal (`SchoolSessions::import_credentials`).
    service
        .credential_backup()
        .enable(&password, core.sessions())
        .await
        .map_err(coded)?;
    Ok(true)
}

/// Encrypts the copy again under `password`, once `current` has opened it.
#[tauri::command]
pub(crate) async fn change_cloud_credential_sync_password(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    service: tauri::State<'_, DesktopCloudService<OsSecretVault>>,
    current: String,
    password: String,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    let core = crate::core_ports::core(&app);
    service
        .credential_backup()
        .change_password(&current, &password, core.sessions())
        .await
        .map_err(coded)?;
    Ok(true)
}

#[tauri::command]
pub(crate) fn clear_cloud_credential_sync_password(
    webview: tauri::Webview,
    service: tauri::State<'_, DesktopCloudService<OsSecretVault>>,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    service.credential_backup().disable().map_err(coded)?;
    Ok(true)
}

/// Deletes the copy, which turns the sync off on every device.
#[tauri::command]
pub(crate) async fn delete_cloud_credential_sync(
    webview: tauri::Webview,
    service: tauri::State<'_, DesktopCloudService<OsSecretVault>>,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    service.credential_backup().delete().await.map_err(coded)?;
    Ok(true)
}
