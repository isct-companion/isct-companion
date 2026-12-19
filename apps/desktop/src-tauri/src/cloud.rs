pub(crate) use app_core::cloud::CloudProvider;
#[cfg(target_os = "macos")]
use app_core::cloud::TaggedWorkspace;
use app_core::{
    cloud::{
        google_drive::{GoogleDrive, Pkce},
        CloudSyncError, CredentialBackup,
    },
    ports::{
        installed_client, CloudWorkspaceFile, DocumentError, DocumentFuture, NativeBrowserAuth,
        OAuthClient, SecretVault, WorkspaceTransport,
    },
};
use tokio_util::sync::CancellationToken;

/// Drive's REST calls and token refresh live in Core; the desktop shell runs
/// the system browser and keeps the iCloud store.
pub(crate) struct DesktopCloudService<V: SecretVault> {
    drive: GoogleDrive<Pkce<V>>,
    shutdown: CancellationToken,
    #[cfg(target_os = "macos")]
    icloud: TaggedWorkspace<crate::icloud::Store>,
}

impl<V: SecretVault> DesktopCloudService<V> {
    pub(crate) fn new(vault: V) -> Result<Self, CloudSyncError> {
        // A build without the client still opens; Drive then fails to sign in.
        let client = installed_client().unwrap_or(OAuthClient {
            id: String::new(),
            secret: None,
        });
        let pkce = Pkce::new(vault, client)?;
        Ok(Self {
            drive: GoogleDrive::new(pkce)?,
            shutdown: CancellationToken::new(),
            #[cfg(target_os = "macos")]
            icloud: TaggedWorkspace::new(crate::icloud::Store),
        })
    }

    fn vault(&self) -> &V {
        self.drive.authorization().vault()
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

    pub(crate) fn credential_backup(&self) -> CredentialBackup<'_, V, GoogleDrive<Pkce<V>>> {
        CredentialBackup::new(self.vault(), &self.drive)
    }
}

impl<V: SecretVault> WorkspaceTransport for DesktopCloudService<V> {
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
    ) -> DocumentFuture<'a, Option<CloudWorkspaceFile>> {
        #[cfg(target_os = "macos")]
        if provider == CloudProvider::Icloud {
            return self.icloud.read(provider);
        }
        self.drive.read(provider)
    }

    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        file: &'a CloudWorkspaceFile,
        expected: Option<&'a CloudWorkspaceFile>,
    ) -> DocumentFuture<'a, ()> {
        #[cfg(target_os = "macos")]
        if provider == CloudProvider::Icloud {
            return self.icloud.write(provider, file, expected);
        }
        self.drive.write(provider, file, expected)
    }

    fn disconnect(&self, provider: CloudProvider) -> Result<(), DocumentError> {
        #[cfg(target_os = "macos")]
        if provider == CloudProvider::Icloud {
            return self.icloud.disconnect(provider);
        }
        self.drive.disconnect(provider)
    }
}
