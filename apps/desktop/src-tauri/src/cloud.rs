pub(crate) use app_core::cloud::CloudProvider;
#[cfg(target_os = "macos")]
use app_core::cloud::TaggedWorkspace;
use app_core::{
    cloud::{
        google_drive::{GoogleDrive, Pkce},
        CloudSyncError, CredentialBackup,
    },
    os_vault::OsVault,
    ports::{
        installed_client, CloudWorkspaceFile, DocumentError, DocumentFuture, NativeBrowserAuth,
        OAuthClient, WorkspaceTransport,
    },
};
use std::sync::{Mutex, PoisonError};
use tokio_util::sync::CancellationToken;

/// Drive's REST calls and token refresh live in Core; the desktop shell runs
/// the system browser and keeps the iCloud store.
pub(crate) struct DesktopCloudService {
    /// Ends the sign-in waiting on the browser; each cancel leaves a new one.
    sign_in: Mutex<CancellationToken>,
    drive: GoogleDrive<Pkce<OsVault>>,
    shutdown: CancellationToken,
    #[cfg(target_os = "macos")]
    icloud: TaggedWorkspace<crate::icloud::Store>,
}

impl DesktopCloudService {
    pub(crate) fn new(vault: OsVault) -> Result<Self, CloudSyncError> {
        // A build without the client still opens; Drive then fails to sign in.
        let client = installed_client().unwrap_or(OAuthClient { id: String::new(), secret: None });
        let pkce = Pkce::new(vault, client)?;
        Ok(Self {
            sign_in: Mutex::new(CancellationToken::new()),
            drive: GoogleDrive::new(pkce)?,
            shutdown: CancellationToken::new(),
            #[cfg(target_os = "macos")]
            icloud: TaggedWorkspace::new(crate::icloud::Store),
        })
    }

    pub(crate) async fn connect(
        &self,
        override_id: Option<&str>,
        browser: &dyn NativeBrowserAuth,
    ) -> Result<(), CloudSyncError> {
        let cancel = self
            .sign_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        self.drive
            .authorization()
            .connect(override_id, browser, &cancel)
            .await
    }

    /// Stops waiting for the browser, which cannot tell that its page was closed.
    pub(crate) fn cancel_sign_in(&self) {
        let mut sign_in = self.sign_in.lock().unwrap_or_else(PoisonError::into_inner);
        sign_in.cancel();
        *sign_in = self.shutdown.child_token();
    }

    pub(crate) fn shutdown(&self) {
        self.shutdown.cancel();
        self.cancel_sign_in();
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

impl WorkspaceTransport for DesktopCloudService {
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

#[cfg(test)]
#[path = "tests/cloud.rs"]
mod tests;
