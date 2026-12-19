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
/// Drive's authorization mechanism is selected for the native build target:
/// PKCE in a web authentication session on iOS, the OS account's tokens on
/// Android (and on the hosts the bindings are generated and tested on).
pub(crate) enum DriveAuth {
    #[cfg(target_os = "ios")]
    Pkce {
        pkce: Pkce<Vault>,
        browser: BrowserAuth,
    },
    #[cfg(not(target_os = "ios"))]
    Tokens {
        tokens: Arc<dyn NativeDriveTokens>,
        vault: Vault,
    },
}

#[cfg(not(target_os = "ios"))]
const DRIVE_CONNECTED: &str = "connected";

impl DriveAuth {
    #[cfg(target_os = "ios")]
    pub(crate) fn new(
        vault: Arc<dyn NativeVault>,
        session: Option<Arc<dyn NativeWebAuthSession>>,
        client_id: Option<String>,
    ) -> Result<Option<Self>, SdkError> {
        let (Some(session), Some(id)) = (session, client_id) else {
            return Ok(None);
        };
        Ok(Some(Self::Pkce {
            pkce: Pkce::new(Vault(vault), OAuthClient { id, secret: None })?,
            browser: BrowserAuth(session),
        }))
    }

    #[cfg(not(target_os = "ios"))]
    pub(crate) fn new(
        vault: Arc<dyn NativeVault>,
        tokens: Option<Arc<dyn NativeDriveTokens>>,
    ) -> Option<Self> {
        tokens.map(|tokens| Self::Tokens {
            tokens,
            vault: Vault(vault),
        })
    }

    pub(crate) fn authorized(&self) -> Result<bool, CloudSyncError> {
        match self {
            #[cfg(target_os = "ios")]
            Self::Pkce { pkce, .. } => Ok(pkce.authorized()?),
            #[cfg(not(target_os = "ios"))]
            Self::Tokens { vault, .. } => core::SecretVault::load(vault, VAULT_ACCOUNT)
                .map(|saved| saved.as_deref() == Some(DRIVE_CONNECTED))
                .map_err(|error| DocumentError::from(error).into()),
        }
    }

    async fn connect(&self, _cancel: &CancellationToken) -> Result<(), CloudSyncError> {
        match self {
            #[cfg(target_os = "ios")]
            Self::Pkce { pkce, browser } => pkce.connect(browser, _cancel).await,
            #[cfg(not(target_os = "ios"))]
            Self::Tokens { tokens, vault } => {
                tokens
                    .access_token(SCOPE.into(), true)
                    .await
                    .map_err(sign_in_error)?;
                core::SecretVault::store(vault, VAULT_ACCOUNT, DRIVE_CONNECTED)
                    .map_err(|error| DocumentError::from(error).into())
            }
        }
    }
}

impl DriveAuthorization for DriveAuth {
    fn access_token<'a>(&'a self, _refresh: bool) -> DocumentFuture<'a, String> {
        match self {
            #[cfg(target_os = "ios")]
            Self::Pkce { pkce, .. } => pkce.access_token(_refresh),
            // The OS refreshes its own tokens; a background request never shows UI.
            #[cfg(not(target_os = "ios"))]
            Self::Tokens { tokens, .. } => Box::pin(async move {
                tokens
                    .access_token(SCOPE.into(), false)
                    .await
                    .map_err(|error| DocumentError::Failed(error.failure()))
            }),
        }
    }
    fn disconnect(&self) -> Result<(), DocumentError> {
        match self {
            #[cfg(target_os = "ios")]
            Self::Pkce { pkce, .. } => pkce.disconnect(),
            #[cfg(not(target_os = "ios"))]
            Self::Tokens { tokens, vault } => {
                core::SecretVault::delete(vault, VAULT_ACCOUNT)?;
                tokens
                    .sign_out()
                    .map_err(|error| DocumentError::Failed(error.failure()))
            }
        }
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
    fn signed_in(&self, _: app_core::cloud::CloudProvider) -> Result<bool, CloudSyncError> {
        self.0
            .ok_or(CloudSyncError::UnsupportedProvider)?
            .authorized()
    }
    fn sign_in(&self, _: app_core::cloud::CloudProvider) -> CloudFuture<'_, ()> {
        Box::pin(async move {
            self.0
                .ok_or(CloudSyncError::UnsupportedProvider)?
                .connect(self.1)
                .await
        })
    }
}

/// Lets the session keep the `DriveAuth` it signs in with while Drive's
/// store, inside the transport, uses the same one.
pub(crate) struct SharedDrive(pub Arc<DriveAuth>);
impl DriveAuthorization for SharedDrive {
    fn access_token<'a>(&'a self, refresh: bool) -> DocumentFuture<'a, String> {
        self.0.access_token(refresh)
    }
    fn disconnect(&self) -> Result<(), DocumentError> {
        self.0.disconnect()
    }
}
