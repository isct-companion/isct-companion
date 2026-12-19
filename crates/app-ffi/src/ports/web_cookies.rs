//! The web cookies: the store the shell's school pages share, and the cookies
//! it reads from the store of a sign-in by hand.
#[cfg(not(feature = "volatile-web-sessions"))]
use crate::json::project_input;
use crate::SdkError;
use std::sync::Arc;

/// The shell's web cookie store. Core writes an account's identity before it
/// opens a school page for the person, and clears every school website when an
/// account goes; it never reads the store. Core runs the calls one at a time,
/// in order, and decides which writes are stale: a shell answers each call once
/// the platform's completion callback ran, however long that takes, and never
/// gives up on one itself.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeWebCookies: Send + Sync {
    /// Writes each cookie with the platform's own `Set-Cookie` parser for its
    /// URL (never rebuilt from properties: that loses a Domain's leading dot).
    async fn write(&self, cookies: Vec<WebCookie>) -> Result<(), SdkError>;
    /// Removes every school website's data (`is_school_domain`), both
    /// accounts' alike.
    async fn clear(&self) -> Result<(), SdkError>;
}

/// One identity cookie as the school sent it: the response URL and the raw
/// `Set-Cookie` value.
#[derive(Clone, Debug, uniffi::Record)]
pub struct WebCookie {
    pub url: String,
    pub set_cookie: String,
}

/// Whether a cookie's or a website data record's domain is a school
/// website's, which the shell's `NativeWebCookies::clear` removes.
#[uniffi::export]
pub fn is_school_domain(domain: String) -> bool {
    app_core::school::is_school_domain(&domain)
}

/// One cookie as the shell read it from the store of a sign-in by hand
/// (`NativeBrowser::apart_cookies`), with every attribute the platform keeps.
#[derive(Clone, Debug, uniffi::Record)]
pub struct WebCookieRead {
    pub name: String,
    pub value: String,
    /// As the platform reports it, a leading dot for a domain cookie.
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// The `SameSite` value; `None` when the platform reports none.
    pub same_site: Option<String>,
    /// Unix seconds; `None` for a session cookie.
    pub expires: Option<i64>,
}

impl From<WebCookieRead> for app_core::ports::WebCookieRead {
    fn from(read: WebCookieRead) -> Self {
        Self {
            name: read.name,
            value: read.value,
            domain: read.domain,
            path: read.path,
            secure: read.secure,
            http_only: read.http_only,
            same_site: read.same_site,
            expires: read.expires,
        }
    }
}

#[cfg(not(feature = "volatile-web-sessions"))]
impl From<app_core::ports::WebCookieRead> for WebCookieRead {
    fn from(read: app_core::ports::WebCookieRead) -> Self {
        Self {
            name: read.name,
            value: read.value,
            domain: read.domain,
            path: read.path,
            secure: read.secure,
            http_only: read.http_only,
            same_site: read.same_site,
            expires: read.expires,
        }
    }
}

/// The addresses whose cookies `NativeBrowser::apart_cookies` answers for a
/// sign-in view of `site`, where the engine is asked by address (Android).
#[cfg(not(feature = "volatile-web-sessions"))]
#[uniffi::export]
pub fn identity_pages(site: crate::types::SchoolSite) -> Result<Vec<String>, SdkError> {
    let pages = app_core::school::identity_pages(project_input(site)?);
    Ok(pages.iter().map(|page| (*page).to_owned()).collect())
}

/// The cookie a line of Android's `CookieManagerCompat.getCookieInfo` names.
#[cfg(not(feature = "volatile-web-sessions"))]
#[uniffi::export]
pub fn read_cookie_info(line: String) -> Option<WebCookieRead> {
    app_core::ports::read_cookie_info(&line).map(Into::into)
}

pub(crate) struct WebCookies(pub Arc<dyn NativeWebCookies>);

impl app_core::ports::SharedStore for WebCookies {
    fn write(
        &self,
        cookies: Vec<app_core::ports::WebCookie>,
    ) -> app_core::ports::BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            self.0
                .write(
                    cookies
                        .into_iter()
                        .map(|cookie| WebCookie {
                            url: cookie.url,
                            set_cookie: cookie.set_cookie,
                        })
                        .collect(),
                )
                .await
                .map_err(|error| error.to_string())
        })
    }

    fn clear(&self) -> app_core::ports::BoxFuture<'_, Result<(), String>> {
        Box::pin(async move { self.0.clear().await.map_err(|error| error.to_string()) })
    }
}
