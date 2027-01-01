//! What only one of the two systems brings: iOS its iCloud store and web
//! authentication, Android its browser and Google's account tokens.
use super::{
    google_drive::DriveAuth, NativeBrowserOpener, NativeCloud, NativeDriveTokens, NativeVault,
    NativeWebAuthSession,
};
use crate::SdkError;
#[cfg(not(feature = "demo"))]
use app_core::exam_share::ExamSignIn;
use std::sync::Arc;

/// A shell gives its own system's case.
// Both are in the type on every target: the bindings are generated from the
// host's library, and a signature that differed from the phone's would not load.
// Each target compiles only what its own case needs.
#[derive(uniffi::Enum)]
pub enum PlatformPorts {
    Ios {
        /// None when the build lacks the iCloud container.
        cloud: Option<Arc<dyn NativeCloud>>,
        /// Google sign-in, with the app's registered client.
        web_auth: Arc<dyn NativeWebAuthSession>,
        google_client_id: Option<String>,
    },
    Android {
        /// The browser Core's loopback sign-in opens.
        browser_opener: Arc<dyn NativeBrowserOpener>,
        /// Drive's tokens from the system's account.
        drive_tokens: Arc<dyn NativeDriveTokens>,
    },
}

/// The ports as Core's services take them.
#[derive(Default)]
pub(crate) struct Connected {
    pub cloud: Option<Arc<dyn NativeCloud>>,
    pub drive: Option<DriveAuth>,
    #[cfg(not(feature = "demo"))]
    pub exam_sign_in: Option<ExamSignIn>,
}

impl PlatformPorts {
    // The demo scene's fictional workspace never reaches a cloud: no store, so
    // it supports no provider.
    #[cfg(feature = "demo")]
    pub(crate) fn connect(self, _: &Arc<dyn NativeVault>) -> Result<Connected, SdkError> {
        Ok(Connected::default())
    }

    #[cfg(all(not(feature = "demo"), target_os = "ios"))]
    pub(crate) fn connect(self, vault: &Arc<dyn NativeVault>) -> Result<Connected, SdkError> {
        use super::BrowserAuth;
        use app_core::ports::OAuthClient;

        let Self::Ios {
            cloud,
            web_auth,
            google_client_id,
        } = self
        else {
            return Err(another_system());
        };
        let Some(id) = google_client_id else {
            return Ok(Connected { cloud, ..Connected::default() });
        };
        let client = OAuthClient { id, secret: None };
        Ok(Connected {
            cloud,
            drive: Some(DriveAuth::new(vault.clone(), web_auth.clone(), client.clone())?),
            exam_sign_in: Some(ExamSignIn {
                client,
                browser: Arc::new(BrowserAuth(web_auth)),
            }),
        })
    }

    #[cfg(all(not(feature = "demo"), not(target_os = "ios")))]
    pub(crate) fn connect(self, vault: &Arc<dyn NativeVault>) -> Result<Connected, SdkError> {
        use super::BrowserAuth;

        match self {
            Self::Android { browser_opener, drive_tokens } => Ok(Connected {
                cloud: None,
                drive: Some(DriveAuth::new(vault.clone(), drive_tokens)),
                exam_sign_in: app_core::ports::installed_client().map(|client| ExamSignIn {
                    client,
                    browser: Arc::new(BrowserAuth(browser_opener)),
                }),
            }),
            #[cfg(target_os = "android")]
            Self::Ios { .. } => Err(another_system()),
            // The hosts that test the SDK stand in for both phones.
            #[cfg(not(target_os = "android"))]
            Self::Ios { cloud, .. } => Ok(Connected { cloud, ..Connected::default() }),
        }
    }
}

#[cfg(all(not(feature = "demo"), any(target_os = "ios", target_os = "android")))]
fn another_system() -> SdkError {
    SdkError::new(crate::types::ErrorCode::InvalidInput, "These ports are another system's")
}
