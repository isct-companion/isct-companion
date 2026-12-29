//! Google sign-ins, all through [`sign_in`]: the platform owns the browser, callers
//! store the tokens.

pub mod code_exchange;
#[cfg(not(target_os = "ios"))]
pub mod loopback;

use crate::{http::BoxFuture, lock::Guarded};
use app_rules::error::{Coded, ErrorCode};
use code_exchange::{CodeExchange, OAuthClient, Options, PendingAuthorization, Tokens};
use std::{future::Future, sync::Mutex};
use tokio_util::sync::CancellationToken;
use url::Url;

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum OAuthError {
    #[error("OAuth configuration is invalid.")]
    Configuration,
    #[error("Secure random bytes are unavailable.")]
    Random,
    #[error("OAuth callback is invalid.")]
    Callback,
    #[error("OAuth state did not match.")]
    State,
    #[error("OAuth authorization was declined.")]
    Cancelled,
    #[error("OAuth authorization timed out.")]
    Timeout,
    #[error("An authorization is already running.")]
    Busy,
    #[error("The system browser could not be opened.")]
    Browser,
    #[error("OAuth loopback listener failed.")]
    Loopback,
    #[error("OAuth token request failed.")]
    Request,
    #[error("OAuth token response was invalid.")]
    Response,
    #[error("OAuth token request was rejected (HTTP {status}{detail}).")]
    Rejected { status: u16, detail: &'static str },
}

impl Coded for OAuthError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Cancelled => ErrorCode::Cancelled,
            Self::Timeout => ErrorCode::Timeout,
            Self::Busy => ErrorCode::Busy,
            Self::Request => ErrorCode::Network,
            Self::Browser => ErrorCode::Callback,
            Self::Configuration | Self::Response | Self::Rejected { .. } => ErrorCode::Unavailable,
            Self::Random | Self::Callback | Self::State | Self::Loopback => ErrorCode::Internal,
        }
    }
}

#[cfg(target_os = "ios")]
pub trait NativeBrowserAuth: Send + Sync {
    fn authenticate<'a>(
        &'a self,
        url: &'a Url,
        callback_scheme: &'a str,
    ) -> BoxFuture<'a, Result<String, OAuthError>>;
    fn cancel(&self) -> BoxFuture<'_, ()>;
}
#[cfg(not(target_os = "ios"))]
pub trait NativeBrowserAuth: Send + Sync {
    fn authenticate<'a>(&'a self, url: &'a Url) -> BoxFuture<'a, Result<(), OAuthError>>;
}

/// How long a person has to finish one authorization in the browser.
const AUTHORIZATION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

/// One Google sign-in, whatever it is for: the person's part in the browser,
/// then the exchange of what it answered. `cancel` ends either.
pub async fn sign_in(
    client: &OAuthClient,
    options: Options<'_>,
    browser: &dyn NativeBrowserAuth,
    cancel: &CancellationToken,
) -> Result<Tokens, OAuthError> {
    let (pending, callback) = authorize(client, options, browser, cancel).await?;
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(OAuthError::Cancelled),
        tokens = async { CodeExchange::new()?.exchange(client, &pending, &callback).await } => tokens,
    }
}

/// The sign-in a service has open in the browser. The person can end it, and
/// starting another ends it too: whoever starts over has given up on the first.
#[derive(Default)]
pub struct OpenSignIn {
    cancel: Mutex<CancellationToken>,
    /// Held until the one before is over and its port is free.
    one: tokio::sync::Mutex<()>,
}

impl OpenSignIn {
    /// Runs `work` with a token that `cancel`, [`Self::cancel`] and the next run end.
    pub async fn run<T, F: Future<Output = T>>(
        &self,
        cancel: &CancellationToken,
        work: impl FnOnce(CancellationToken) -> F,
    ) -> T {
        let cancel = cancel.child_token();
        std::mem::replace(&mut *self.cancel.guard(), cancel.clone()).cancel();
        let _one = self.one.lock().await;
        work(cancel).await
    }

    pub fn cancel(&self) {
        self.cancel.guard().cancel();
    }
}

/// The system session returns through the client's own URL scheme. Cancelling
/// or timing out closes the sheet.
#[cfg(target_os = "ios")]
async fn authorize(
    client: &OAuthClient,
    options: Options<'_>,
    browser: &dyn NativeBrowserAuth,
    cancel: &CancellationToken,
) -> Result<(PendingAuthorization, Url), OAuthError> {
    let redirect = client.ios_redirect()?;
    let pending = code_exchange::begin(&client.id, redirect.clone(), options)?;
    let authorize = browser.authenticate(&pending.url, redirect.scheme());
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(OAuthError::Cancelled),
        result = tokio::time::timeout(AUTHORIZATION_TIMEOUT, authorize) => {
            result.unwrap_or(Err(OAuthError::Timeout))
        }
    };
    if matches!(result, Err(OAuthError::Cancelled | OAuthError::Timeout)) {
        browser.cancel().await;
    }
    let callback = Url::parse(&result?).map_err(|_| OAuthError::Callback)?;
    Ok((pending, callback))
}

/// The browser returns to a loopback listener.
#[cfg(not(target_os = "ios"))]
async fn authorize(
    client: &OAuthClient,
    options: Options<'_>,
    browser: &dyn NativeBrowserAuth,
    cancel: &CancellationToken,
) -> Result<(PendingAuthorization, Url), OAuthError> {
    let listener = loopback::Loopback::bind(options.port).await?;
    let pending = code_exchange::begin(&client.id, listener.redirect().clone(), options)?;
    let callback = listener
        .authenticate(browser, &pending, cancel, AUTHORIZATION_TIMEOUT)
        .await?;
    Ok((pending, callback))
}
