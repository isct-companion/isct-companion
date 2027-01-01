//! The clouds this shell syncs with: Drive through Core, and on Apple's side
//! CloudKit (`icloud`).
pub(crate) use app_core::cloud::CloudProvider;
use app_core::{
    cloud::{
        google_drive::{GoogleDrive, Pkce},
        CloudSyncError, CredentialBackup,
    },
    os_vault::OsVault,
    ports::{
        installed_client, DocumentError, DocumentFuture, NativeBrowserAuth, OAuthClient,
        ObjectStore, StoredObject,
    },
};
use tokio_util::sync::CancellationToken;

/// Drive's REST calls and token refresh live in Core; the desktop shell runs
/// the system browser and keeps the iCloud store.
pub(crate) struct DesktopCloudService {
    drive: GoogleDrive<Pkce<OsVault>>,
    shutdown: CancellationToken,
}

impl DesktopCloudService {
    pub(crate) fn new(vault: OsVault) -> Result<Self, CloudSyncError> {
        // A build without the client still opens; Drive then fails to sign in.
        let client = installed_client().unwrap_or(OAuthClient { id: String::new(), secret: None });
        let pkce = Pkce::new(vault, client)?;
        Ok(Self {
            drive: GoogleDrive::new(pkce)?,
            shutdown: CancellationToken::new(),
        })
    }

    pub(crate) async fn connect(
        &self,
        override_id: Option<&str>,
        browser: &dyn NativeBrowserAuth,
    ) -> Result<(), CloudSyncError> {
        self.drive
            .authorization()
            .connect(override_id, browser, &self.shutdown)
            .await
    }

    pub(crate) fn shutdown(&self) {
        self.shutdown.cancel();
    }

    pub(crate) fn drive_signed_in(&self) -> Result<bool, DocumentError> {
        self.drive.authorization().authorized()
    }

    pub(crate) fn authorized_providers(&self) -> Result<Vec<CloudProvider>, DocumentError> {
        Ok(if self.drive_signed_in()? {
            vec![CloudProvider::GoogleDrive]
        } else {
            Vec::new()
        })
    }

    pub(crate) fn credential_backup(
        &self,
    ) -> CredentialBackup<'_, OsVault, GoogleDrive<Pkce<OsVault>>> {
        CredentialBackup::new(self.drive.authorization().vault(), &self.drive)
    }
}

impl DesktopCloudService {
    fn store(&self, provider: CloudProvider) -> &dyn ObjectStore {
        #[cfg(target_os = "macos")]
        if provider == CloudProvider::Icloud {
            return &crate::icloud::Store;
        }
        #[cfg(not(target_os = "macos"))]
        let _ = provider;
        &self.drive
    }
}

impl ObjectStore for DesktopCloudService {
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
        name: &'a str,
    ) -> DocumentFuture<'a, Vec<StoredObject>> {
        self.store(provider).read(provider, name)
    }

    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        name: &'a str,
        bytes: Vec<u8>,
        replaces: Vec<String>,
    ) -> DocumentFuture<'a, ()> {
        self.store(provider).write(provider, name, bytes, replaces)
    }

    fn disconnect(&self, provider: CloudProvider) -> Result<(), DocumentError> {
        self.store(provider).disconnect(provider)
    }
}
