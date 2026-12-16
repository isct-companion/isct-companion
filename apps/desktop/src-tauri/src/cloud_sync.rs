//! Native cloud ports; queue, restore and retry policy live in Core.
use crate::CommandError;
use crate::{cloud::DesktopCloudService, secrets::OsSecretVault};
use app_core::cloud_sync::document::{
    BoxFuture, CloudWorkspaceFile, DocumentCloud, DocumentError, WorkspaceTransport,
};
pub(crate) use app_core::cloud_sync::{CloudProvider, Direction, SyncState};
use app_core::cloud_sync::{CloudServices, CloudSignIn, RestorePreview};
use serde_json::Value;
use std::{path::PathBuf, sync::Arc};
use tauri::{AppHandle, Manager};

/// Reads the managed service on each call so the transport never outlives it.
struct NativeCloud(AppHandle);
impl WorkspaceTransport for NativeCloud {
    fn read<'a>(&'a self, provider: CloudProvider) -> BoxFuture<'a, Option<CloudWorkspaceFile>> {
        WorkspaceTransport::read(self.service(), provider)
    }
    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        file: &'a CloudWorkspaceFile,
        expected: Option<&'a CloudWorkspaceFile>,
    ) -> BoxFuture<'a, ()> {
        WorkspaceTransport::write(self.service(), provider, file, expected)
    }
    fn disconnect(&self, provider: CloudProvider) -> Result<(), DocumentError> {
        WorkspaceTransport::disconnect(self.service(), provider)
    }
}
impl NativeCloud {
    fn service(&self) -> &DesktopCloudService<OsSecretVault> {
        self.0.state::<DesktopCloudService<OsSecretVault>>().inner()
    }
}
pub(crate) fn services(app: &AppHandle) -> CloudServices {
    CloudServices {
        backup: crate::commands::backup::service(app),
        transport: Arc::new(DocumentCloud::new(NativeCloud(app.clone()), device_name())),
        events: Arc::new(crate::core_ports::DesktopEvents(app.clone())),
    }
}

/// The name the person gave this computer (System Settings › General ›
/// Sharing), which the restore list shows for its versions.
#[cfg(target_os = "macos")]
fn device_name() -> Option<String> {
    use core_foundation::{base::TCFType, string::CFString};
    use system_configuration_sys::dynamic_store_copy_specific::SCDynamicStoreCopyComputerName;
    // SAFETY: a null store reads the default dynamic store and a null
    // encoding pointer is allowed; the returned string follows the Create
    // rule, so wrapping it takes the one reference it carries.
    let name = unsafe { SCDynamicStoreCopyComputerName(std::ptr::null(), std::ptr::null_mut()) };
    (!name.is_null()).then(|| unsafe { CFString::wrap_under_create_rule(name) }.to_string())
}

/// Windows' device name (Settings › System › About), which Windows keeps in
/// `COMPUTERNAME` for every process.
#[cfg(target_os = "windows")]
fn device_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

pub(crate) struct CloudSync(pub(crate) app_core::cloud_sync::CloudSync);
impl CloudSync {
    pub(crate) fn new(
        journal: PathBuf,
        authorized: &[CloudProvider],
    ) -> Result<Self, CommandError> {
        // The demo scene's fictional workspace never reaches a cloud: it
        // supports no provider, so none can be switched on.
        #[cfg(feature = "demo")]
        let supported: [CloudProvider; 0] = [];
        #[cfg(not(feature = "demo"))]
        let supported = [
            CloudProvider::GoogleDrive,
            #[cfg(icloud)]
            CloudProvider::Icloud,
        ];
        app_core::cloud_sync::CloudSync::new(journal, &supported, authorized)
            .map(Self)
            .map_err(CommandError::from)
    }
    pub(crate) fn state(&self) -> Result<SyncState, CommandError> {
        self.0.state().map_err(CommandError::from)
    }
    pub(crate) async fn changed(app: &AppHandle) {
        if let Some(sync) = app.try_state::<Self>() {
            if let Err(error) = sync.0.changed(services(app)).await {
                log::error!("Could not journal cloud update: {error}");
            }
        }
    }
    pub(crate) async fn set_provider(
        &self,
        app: &AppHandle,
        provider: CloudProvider,
        enabled: bool,
        sign_in: &dyn CloudSignIn,
    ) -> Result<SyncState, CommandError> {
        self.0
            .set_enabled(services(app), provider, enabled, sign_in)
            .await
            .map_err(CommandError::from)
    }
    pub(crate) async fn set_automatic(
        &self,
        app: &AppHandle,
        automatic: bool,
    ) -> Result<SyncState, CommandError> {
        self.0
            .set_automatic(services(app), automatic)
            .await
            .map_err(CommandError::from)
    }
    pub(crate) async fn sync(
        &self,
        app: &AppHandle,
        direction: Direction,
    ) -> Result<SyncState, CommandError> {
        self.0
            .sync(services(app), direction)
            .await
            .map_err(CommandError::from)
    }
    pub(crate) async fn resume(&self, app: &AppHandle) -> Result<SyncState, CommandError> {
        self.0
            .resume(services(app))
            .await
            .map_err(CommandError::from)
    }
    pub(crate) async fn prepare_reset(&self, app: &AppHandle) -> Result<(), CommandError> {
        self.0
            .prepare_reset(services(app))
            .await
            .map_err(CommandError::from)
    }
    pub(crate) async fn preview_restore(
        &self,
        app: &AppHandle,
        id: String,
    ) -> Result<RestorePreview, CommandError> {
        self.0
            .preview_restore(services(app), id)
            .await
            .map_err(CommandError::from)
    }
    pub(crate) async fn restore(
        &self,
        app: &AppHandle,
        id: &str,
    ) -> Result<SyncState, CommandError> {
        self.0
            .restore(services(app), id.to_owned())
            .await
            .map_err(CommandError::from)
    }
    pub(crate) async fn restore_document(
        &self,
        app: &AppHandle,
        document: &Value,
    ) -> Result<SyncState, CommandError> {
        self.0
            .restore_document(services(app), document.clone())
            .await
            .map_err(CommandError::from)
    }
}
