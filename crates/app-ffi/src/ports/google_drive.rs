//! Google Drive's authorization: how each target signs in to Drive and gets
//! an access token.
#[cfg(target_os = "ios")]
use super::browser_auth::{BrowserAuth, NativeWebAuthSession};
use super::vault::{NativeVault, Vault};
#[cfg(not(target_os = "ios"))]
use crate::types::ErrorCode;
use crate::SdkError;
#[cfg(target_os = "ios")]
use app_core::{cloud::google_drive::Pkce, ports::OAuthClient};
#[cfg(not(target_os = "ios"))]
use app_core::{
    cloud::google_drive::{SCOPE, VAULT_ACCOUNT},
    ports as core,
};
use app_core::{
    cloud::CloudSyncError,
    ports::{CloudFuture, CloudSignIn, DocumentError, DocumentFuture, DriveAuthorization},
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Hands out Drive access tokens from the OS account system (Android's
/// Google Identity authorization), which keeps the grant itself.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeDriveTokens: Send + Sync {
    /// A current token for `scope`. With `interactive` false, fail instead of
    /// showing any UI.
    async fn access_token(&self, scope: String, interactive: bool) -> Result<String, SdkError>;
    /// Forgets this device's Drive token. Never revoke the grant: Google
    /// revokes it for every client of the project, which would sign the
    /// person's other devices out of Drive too.
    fn sign_out(&self) -> Result<(), SdkError>;
}

/// Sign-in and both Drive stores share the PKCE grant and its sign-in lock.
#[cfg(target_os = "ios")]
#[derive(Clone)]
pub(crate) struct DriveAuth {
    pkce: Arc<Pkce<Vault>>,
    browser: BrowserAuth,
}

#[cfg(target_os = "ios")]
impl DriveAuth {
    pub(crate) fn new(
        vault: Arc<dyn NativeVault>,
        session: Option<Arc<dyn NativeWebAuthSession>>,
        client_id: Option<String>,
    ) -> Result<Option<Self>, SdkError> {
        let (Some(session), Some(id)) = (session, client_id) else {
            return Ok(None);
        };
        Ok(Some(Self {
            pkce: Arc::new(Pkce::new(Vault(vault), OAuthClient { id, secret: None })?),
            browser: BrowserAuth(session),
        }))
    }

    pub(crate) fn authorized(&self) -> Result<bool, CloudSyncError> {
        Ok(self.pkce.authorized()?)
    }

    async fn connect(&self, cancel: &CancellationToken) -> Result<(), CloudSyncError> {
        self.pkce.connect(&self.browser, cancel).await
    }
}

#[cfg(target_os = "ios")]
impl DriveAuthorization for DriveAuth {
    fn access_token<'a>(&'a self, refresh: bool) -> DocumentFuture<'a, String> {
        self.pkce.access_token(refresh)
    }

    fn disconnect(&self) -> Result<(), DocumentError> {
        self.pkce.disconnect()
    }
}

// Android and the hosts that generate and test the bindings use OS account tokens.
#[cfg(not(target_os = "ios"))]
#[derive(Clone)]
pub(crate) struct DriveAuth {
    tokens: Arc<dyn NativeDriveTokens>,
    vault: Vault,
}

#[cfg(not(target_os = "ios"))]
const DRIVE_CONNECTED: &str = "connected";

#[cfg(not(target_os = "ios"))]
impl DriveAuth {
    pub(crate) fn new(
        vault: Arc<dyn NativeVault>,
        tokens: Option<Arc<dyn NativeDriveTokens>>,
    ) -> Option<Self> {
        tokens.map(|tokens| Self {
            tokens,
            vault: Vault(vault),
        })
    }

    pub(crate) fn authorized(&self) -> Result<bool, CloudSyncError> {
        core::SecretVault::load(&self.vault, VAULT_ACCOUNT)
            .map(|saved| saved.as_deref() == Some(DRIVE_CONNECTED))
            .map_err(|error| DocumentError::from(error).into())
    }

    async fn connect(&self, _cancel: &CancellationToken) -> Result<(), CloudSyncError> {
        self.tokens
            .access_token(SCOPE.into(), true)
            .await
            .map_err(sign_in_error)?;
        core::SecretVault::store(&self.vault, VAULT_ACCOUNT, DRIVE_CONNECTED)
            .map_err(|error| DocumentError::from(error).into())
    }
}

#[cfg(not(target_os = "ios"))]
impl DriveAuthorization for DriveAuth {
    fn access_token<'a>(&'a self, _refresh: bool) -> DocumentFuture<'a, String> {
        // The OS refreshes its own tokens. A background request never shows UI.
        Box::pin(async move {
            self.tokens
                .access_token(SCOPE.into(), false)
                .await
                .map_err(|error| DocumentError::Failed(error.failure()))
        })
    }

    fn disconnect(&self) -> Result<(), DocumentError> {
        core::SecretVault::delete(&self.vault, VAULT_ACCOUNT)?;
        self.tokens
            .sign_out()
            .map_err(|error| DocumentError::Failed(error.failure()))
    }
}

#[cfg(not(target_os = "ios"))]
fn sign_in_error(e: SdkError) -> CloudSyncError {
    let failure = e.failure();
    match failure.code {
        ErrorCode::Cancelled => CloudSyncError::Cancelled,
        _ => DocumentError::Failed(failure).into(),
    }
}

pub(crate) struct DriveSignIn<'a>(pub Option<&'a DriveAuth>, pub &'a CancellationToken);
impl CloudSignIn for DriveSignIn<'_> {
    fn signed_in(&self) -> Result<bool, CloudSyncError> {
        self.0
            .ok_or(CloudSyncError::UnsupportedProvider)?
            .authorized()
    }
    fn sign_in(&self) -> CloudFuture<'_, ()> {
        Box::pin(async move {
            self.0
                .ok_or(CloudSyncError::UnsupportedProvider)?
                .connect(self.1)
                .await
        })
    }
}
