//! Browser sign-in: the shell shows a provider's sign-in page, in iOS's web
//! authentication session or in Android's browser.
#[cfg(any(target_os = "ios", not(feature = "demo")))]
use crate::types::ErrorCode;
use crate::SdkError;
#[cfg(any(target_os = "ios", not(feature = "demo")))]
use app_core::ports::{BrowserCallback, OAuthError};
#[cfg(any(target_os = "ios", not(feature = "demo")))]
use std::sync::Arc;
#[cfg(any(target_os = "ios", not(feature = "demo")))]
use url::Url;

/// iOS's web authentication session. It returns the URL the session ended
/// at, whose scheme is `callback_scheme`; fail with the code `cancelled`
/// when the person closed it.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeWebAuthSession: Send + Sync {
    async fn authenticate(&self, url: String, callback_scheme: String) -> Result<String, SdkError>;
    /// Closes the session Core gave up on.
    async fn cancel(&self);
}

/// Android's browser: it only opens the page. Core's loopback listener
/// receives the answer.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeBrowserOpener: Send + Sync {
    async fn open_url(&self, url: String) -> Result<(), SdkError>;
}

#[cfg(target_os = "ios")]
pub(crate) struct BrowserAuth(pub Arc<dyn NativeWebAuthSession>);
#[cfg(all(not(target_os = "ios"), not(feature = "demo")))]
pub(crate) struct BrowserAuth(pub Arc<dyn NativeBrowserOpener>);

#[cfg(target_os = "ios")]
impl app_core::ports::NativeBrowserAuth for BrowserAuth {
    fn authenticate<'a>(
        &'a self,
        url: &'a Url,
        BrowserCallback::Scheme(scheme): BrowserCallback<'a>,
    ) -> app_core::ports::BoxFuture<'a, Result<String, OAuthError>> {
        Box::pin(async move {
            self.0
                .authenticate(url.to_string(), scheme.into())
                .await
                .map_err(browser_error)
        })
    }
    fn cancel(&self) -> app_core::ports::BoxFuture<'_, ()> {
        Box::pin(self.0.cancel())
    }
}
#[cfg(all(not(target_os = "ios"), not(feature = "demo")))]
impl app_core::ports::NativeBrowserAuth for BrowserAuth {
    fn authenticate<'a>(
        &'a self,
        url: &'a Url,
        _: BrowserCallback,
    ) -> app_core::ports::BoxFuture<'a, Result<(), OAuthError>> {
        Box::pin(async move {
            self.0
                .open_url(url.to_string())
                .await
                .map_err(browser_error)
        })
    }
}

#[cfg(any(target_os = "ios", not(feature = "demo")))]
fn browser_error(error: SdkError) -> OAuthError {
    match error.failure().code {
        ErrorCode::Cancelled => OAuthError::Cancelled,
        _ => OAuthError::Browser,
    }
}
