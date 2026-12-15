//! Native callbacks implement OS mechanisms, never domain state machines.
use crate::{
    json::{project, project_input},
    types::*,
    SdkError,
};
use app_core::cloud_sync::document::{
    BoxFuture, DocumentCloud, DocumentError, ObjectStore, Providers, StoredObject, TaggedWorkspace,
};
use app_core::cloud_sync::google_drive::{DriveAuthorization, GoogleDrive};
#[cfg(not(target_os = "ios"))]
use app_core::cloud_sync::google_drive::{SCOPE, VAULT_ACCOUNT};
use app_core::cloud_sync::{CloudFuture, CloudSignIn, CloudSyncError};
#[cfg(any(target_os = "ios", not(feature = "demo")))]
use app_core::oauth::{BrowserCallback, OAuthError};
#[cfg(target_os = "ios")]
use app_core::{cloud_sync::google_drive::Pkce, oauth::code_exchange::OAuthClient};
use app_core::{ports as core, school_browser as browser};
use std::sync::{Arc, Mutex, Weak};
use tokio_util::sync::CancellationToken;
use url::Url;

#[uniffi::export(rust, foreign)]
pub trait NativeVault: Send + Sync {
    fn load(&self, account: String) -> Result<Option<String>, SdkError>;
    fn store(&self, account: String, secret: String) -> Result<(), SdkError>;
    fn delete(&self, account: String) -> Result<(), SdkError>;
}
fn vault_error(error: SdkError) -> core::SecretError {
    match error {
        SdkError::Callback { detail } => core::SecretError::Callback(detail),
        other => core::SecretError::Access(other.to_string()),
    }
}
pub(crate) struct Vault(pub Arc<dyn NativeVault>);
impl core::SecretVault for Vault {
    fn load(&self, account: &str) -> Result<Option<String>, core::SecretError> {
        self.0.load(account.into()).map_err(vault_error)
    }
    fn store(&self, account: &str, secret: &str) -> Result<(), core::SecretError> {
        self.0
            .store(account.into(), secret.into())
            .map_err(vault_error)
    }
    fn delete(&self, account: &str) -> Result<(), core::SecretError> {
        self.0.delete(account.into()).map_err(vault_error)
    }
}

#[derive(Clone, uniffi::Enum)]
pub enum BrowserAction {
    /// Also the App's Reload, which opens the last page with a GET.
    Navigate {
        url: String,
    },
    GoBack,
    GoForward,
    Evaluate {
        script: String,
    },
    /// Evaluate only the authorized, visible main document and return its result.
    EvaluateOtp {
        page: PageId,
        script: String,
    },
}
// OTP scripts may contain the seed or a live code; never include them in diagnostics.
impl std::fmt::Debug for BrowserAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Navigate { url } => f.debug_tuple("Navigate").field(url).finish(),
            Self::GoBack => f.write_str("GoBack"),
            Self::GoForward => f.write_str("GoForward"),
            Self::Evaluate { .. } => f.write_str("Evaluate"),
            Self::EvaluateOtp { page, .. } => f.debug_tuple("EvaluateOtp").field(page).finish(),
        }
    }
}
#[derive(Clone, Debug, uniffi::Record)]
pub struct BrowserCommand {
    pub browser: BrowserId,
    pub action_id: u64,
    pub action: BrowserAction,
}
/// How the engine came to start a navigation. `FormResubmit` is the engine
/// about to resend an earlier form: WebKit `.formResubmitted`, Android
/// `onFormResubmission`; `from_history` when it travels back or forward.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum NavigationKind {
    Link,
    FormSubmit,
    BackForward,
    Reload,
    FormResubmit { from_history: bool },
    Other,
    Unknown,
}
impl From<NavigationKind> for browser::NavigationKind {
    fn from(kind: NavigationKind) -> Self {
        match kind {
            NavigationKind::Link => Self::Link,
            NavigationKind::FormSubmit => Self::FormSubmit,
            NavigationKind::BackForward => Self::BackForward,
            NavigationKind::Reload => Self::Reload,
            NavigationKind::FormResubmit { from_history } => Self::FormResubmit { from_history },
            NavigationKind::Other => Self::Other,
            NavigationKind::Unknown => Self::Unknown,
        }
    }
}
/// A frame navigation before it starts, with every fact the engine gives.
#[derive(Clone, Debug, uniffi::Record)]
pub struct NavigationRequest {
    pub page: PageId,
    pub url: String,
    pub main_frame: bool,
    pub kind: NavigationKind,
    pub user_gesture: bool,
    /// A link ⌘-clicked or middle-clicked (iPadOS with a keyboard or
    /// pointer); always false on Android.
    pub elsewhere: bool,
}
/// A window a page asks for. The host keeps the engine's request and
/// configuration to build it from; Core sees the facts.
#[derive(Clone, Debug, uniffi::Record)]
pub struct NewWindowRequest {
    pub opener: PageId,
    pub url: String,
    pub kind: NavigationKind,
    pub user_gesture: bool,
    pub name: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
}
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum DenyReason {
    Closed,
    Background,
    Cleartext,
    Credentials,
    Scheme,
    Resubmission,
    TooManyPopups,
}
impl From<browser::DenyReason> for DenyReason {
    fn from(reason: browser::DenyReason) -> Self {
        use browser::DenyReason as R;
        match reason {
            R::Closed => Self::Closed,
            R::Background => Self::Background,
            R::Cleartext => Self::Cleartext,
            R::Credentials => Self::Credentials,
            R::Scheme => Self::Scheme,
            R::Resubmission => Self::Resubmission,
            R::TooManyPopups => Self::TooManyPopups,
        }
    }
}
#[derive(Clone, Debug, uniffi::Enum)]
pub enum NavigationDecision {
    Allow,
    /// Cancel and open `url` in the system browser.
    External {
        url: String,
    },
    /// Cancel.
    Deny {
        reason: DenyReason,
    },
    /// Cancel, then step past the history entry that would have resent a
    /// form, in the direction the navigation was going.
    SkipEntry,
}
#[derive(Clone, Debug, uniffi::Enum)]
pub enum NewWindowDecision {
    /// Build the window from the engine's request and configuration, show it
    /// over its opener, and report it as `browser`.
    Popup {
        browser: BrowserId,
    },
    External {
        url: String,
    },
    Deny {
        reason: DenyReason,
    },
}
/// Callbacks enqueue native UI work and return promptly. BrowserEvents correlates
/// the completion. A callback must never synchronously wait for the UI thread.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeBrowser: Send + Sync {
    fn attach(&self, events: Arc<BrowserEvents>) -> Result<(), SdkError>;
    fn present(&self, front: Option<crate::types::SchoolWebSurface>) -> Result<(), SdkError>;
    fn ensure(&self, browser: BrowserId, initial_url: String) -> Result<(), SdkError>;
    /// Creates `browser` at `initial_url` with a cookie store of its own,
    /// empty, for the person to sign in by hand in. Until it is disposed, and
    /// what its store holds with it, it is shown in the place of the views of
    /// the sites `over`, popups included; covered, none of them shows. An
    /// engine that cannot keep a second store answers with an error, and the
    /// person signs in on the page itself.
    fn ensure_apart(
        &self,
        browser: BrowserId,
        initial_url: String,
        over: Vec<crate::types::SchoolSite>,
    ) -> Result<(), SdkError>;
    /// The school websites' cookies (`is_school_domain`) in the store
    /// `ensure_apart` made, those of the account's identity at least.
    async fn apart_cookies(&self, browser: BrowserId) -> Result<Vec<WebCookieRead>, SdkError>;
    fn dispatch(&self, command: BrowserCommand) -> Result<(), SdkError>;
    fn dispose(&self, browser: BrowserId) -> Result<(), SdkError>;
    /// Takes the view, with its popups, out of sight and out of input while
    /// Core signs it in (`covered`), or gives it back; the screen shows Core's
    /// sign-in panel (the page's `access`) in its place.
    fn cover(&self, browser: BrowserId, covered: bool) -> Result<(), SdkError>;
    /// The scripts every view and popup runs at the start of each document,
    /// in the main frame only, before the page's own scripts: `WKUserScript`
    /// at `.atDocumentStart`, `WebViewCompat.addDocumentStartJavaScript`.
    /// They replace the ones sent before, in the views and popups open now
    /// and in those created later; an empty list runs nothing.
    fn set_look(&self, scripts: Vec<String>) -> Result<(), SdkError>;
    fn shutdown(&self) -> Result<(), SdkError>;
}
#[derive(uniffi::Object)]
pub struct BrowserEvents {
    listener: Mutex<Option<Weak<dyn browser::SchoolBrowserListener>>>,
}
impl BrowserEvents {
    fn listener(&self) -> Result<Arc<dyn browser::SchoolBrowserListener>, SdkError> {
        self.listener
            .lock()
            .map_err(|_| SdkError::Closed)?
            .as_ref()
            .and_then(Weak::upgrade)
            .ok_or(SdkError::Closed)
    }
}
#[uniffi::export]
impl BrowserEvents {
    pub fn can_present_ui(&self, browser: BrowserId) -> Result<bool, SdkError> {
        Ok(self.listener()?.can_present_ui(project_input(browser)?))
    }

    pub fn page_loaded(
        &self,
        page: PageId,
        cause: Option<u64>,
        url: String,
    ) -> Result<(), SdkError> {
        self.listener()?.page_loaded(browser::PageLoaded {
            page: project_input(page)?,
            cause: cause.map(browser::ActionId),
            url: parse_url(&url)?,
        });
        Ok(())
    }
    /// Recheck Core's authorization immediately before native execution.
    pub fn otp_script_allowed(
        &self,
        page: PageId,
        action_id: u64,
        url: String,
    ) -> Result<bool, SdkError> {
        Ok(self.listener()?.otp_script_allowed(
            project_input(page)?,
            browser::ActionId(action_id),
            &parse_url(&url)?,
        ))
    }
    /// The script's string result, or none if the document changed or evaluation failed.
    pub fn otp_script_result(
        &self,
        page: PageId,
        action_id: u64,
        result: Option<String>,
    ) -> Result<(), SdkError> {
        self.listener()?.otp_script_result(
            project_input(page)?,
            browser::ActionId(action_id),
            result,
        );
        Ok(())
    }
    /// `reason` is `Cancelled` for loads the engine replaced or policy
    /// cancelled; Core never shows those.
    pub fn load_failed(
        &self,
        page: PageId,
        cause: Option<u64>,
        url: Option<String>,
        reason: LoadFailure,
        detail: String,
    ) -> Result<(), SdkError> {
        self.listener()?.load_failed(browser::LoadFailed {
            page: project_input(page)?,
            cause: cause.map(browser::ActionId),
            url: url.map(|v| parse_url(&v)).transpose()?,
            reason: project_input(reason)?,
            message: detail,
        });
        Ok(())
    }
    /// Where the view's or popup's own history can go from its page. Report
    /// it when a page commits or finishes and when a popup is created.
    pub fn history_changed(
        &self,
        browser: BrowserId,
        can_go_back: bool,
        can_go_forward: bool,
    ) -> Result<(), SdkError> {
        self.listener()?.history_changed(
            project_input(browser)?,
            browser::History {
                back: can_go_back,
                forward: can_go_forward,
            },
        );
        Ok(())
    }
    pub fn navigation(&self, request: NavigationRequest) -> Result<NavigationDecision, SdkError> {
        let decision = self
            .listener()?
            .decide_navigation(browser::NavigationRequest {
                page: project_input(request.page)?,
                url: parse_url(&request.url)?,
                main_frame: request.main_frame,
                kind: request.kind.into(),
                user_gesture: request.user_gesture,
                elsewhere: request.elsewhere,
            });
        Ok(match decision {
            browser::NavigationDecision::Allow => NavigationDecision::Allow,
            browser::NavigationDecision::External(url) => {
                NavigationDecision::External { url: url.into() }
            }
            browser::NavigationDecision::Deny(reason) => NavigationDecision::Deny {
                reason: reason.into(),
            },
            browser::NavigationDecision::SkipEntry => NavigationDecision::SkipEntry,
        })
    }
    pub fn new_window(&self, request: NewWindowRequest) -> Result<NewWindowDecision, SdkError> {
        let decision = self.listener()?.new_window(browser::NewWindowRequest {
            opener: project_input(request.opener)?,
            url: parse_url(&request.url)?,
            kind: request.kind.into(),
            user_gesture: request.user_gesture,
            name: request.name,
            features: browser::WindowFeatures {
                width: request.width,
                height: request.height,
            },
        });
        Ok(match decision {
            browser::NewWindowDecision::Popup(id) => NewWindowDecision::Popup {
                browser: project(id)?,
            },
            browser::NewWindowDecision::External(url) => {
                NewWindowDecision::External { url: url.into() }
            }
            browser::NewWindowDecision::Deny(reason) => NewWindowDecision::Deny {
                reason: reason.into(),
            },
        })
    }
    /// A navigation in `page`'s view or popup became a download. `had_page`:
    /// it had committed a page before; `disposition`: the file is shown in
    /// that view or saved. Core disposes a popup left with nothing to show.
    pub fn became_download(
        &self,
        page: PageId,
        had_page: bool,
        disposition: DownloadDisposition,
    ) -> Result<(), SdkError> {
        self.listener()?.became_download(browser::BecameDownload {
            page: project_input(page)?,
            had_page,
            disposition: project_input(disposition)?,
        });
        Ok(())
    }
    pub fn closed(&self, browser: BrowserId) -> Result<(), SdkError> {
        self.listener()?.closed(project_input(browser)?);
        Ok(())
    }
}
pub(crate) struct Browser {
    native: Arc<dyn NativeBrowser>,
    events: Arc<BrowserEvents>,
    pub(crate) shutdown_error: Arc<Mutex<Option<SdkError>>>,
}
impl Browser {
    pub(crate) fn new(native: Arc<dyn NativeBrowser>) -> Self {
        Self {
            native,
            shutdown_error: Arc::new(Mutex::new(None)),
            events: Arc::new(BrowserEvents {
                listener: Mutex::new(None),
            }),
        }
    }
}
fn dispatch_error(e: SdkError) -> browser::BrowserError {
    browser::BrowserError::Dispatch(e.to_string())
}
impl browser::SchoolBrowser for Browser {
    fn attach(
        &self,
        listener: Weak<dyn browser::SchoolBrowserListener>,
    ) -> Result<(), browser::BrowserError> {
        *self
            .events
            .listener
            .lock()
            .map_err(|_| browser::BrowserError::Stopped)? = Some(listener);
        self.native
            .attach(self.events.clone())
            .map_err(dispatch_error)
    }
    fn present(
        &self,
        front: Option<browser::SchoolWebSurface>,
    ) -> Result<(), browser::BrowserError> {
        self.native
            .present(project(front).map_err(dispatch_error)?)
            .map_err(dispatch_error)
    }
    fn ensure(&self, id: browser::BrowserId, initial: Url) -> Result<(), browser::BrowserError> {
        self.native
            .ensure(project(id).map_err(dispatch_error)?, initial.into())
            .map_err(dispatch_error)
    }
    fn ensure_apart(
        &self,
        id: browser::BrowserId,
        initial: Url,
        over: Vec<app_core::lifecycle::SchoolSite>,
    ) -> Result<(), browser::BrowserError> {
        self.native
            .ensure_apart(
                project(id).map_err(dispatch_error)?,
                initial.into(),
                project(over).map_err(dispatch_error)?,
            )
            .map_err(dispatch_error)
    }
    fn apart_cookies(
        &self,
        id: browser::BrowserId,
    ) -> browser::BrowserFuture<'_, Vec<app_core::school_session::WebCookieRead>> {
        Box::pin(async move {
            let id = project(id).map_err(dispatch_error)?;
            let reads = self
                .native
                .apart_cookies(id)
                .await
                .map_err(dispatch_error)?;
            Ok(reads.into_iter().map(Into::into).collect())
        })
    }
    fn dispatch(&self, command: browser::BrowserCommand) -> Result<(), browser::BrowserError> {
        let action = match command.command {
            browser::BrowserAction::Navigate(url) => BrowserAction::Navigate { url: url.into() },
            browser::BrowserAction::GoBack => BrowserAction::GoBack,
            browser::BrowserAction::GoForward => BrowserAction::GoForward,
            browser::BrowserAction::Eval(script) => BrowserAction::Evaluate { script },
            browser::BrowserAction::EvalOtp { page, script } => BrowserAction::EvaluateOtp {
                page: project(page).map_err(dispatch_error)?,
                script: script.0,
            },
        };
        self.native
            .dispatch(BrowserCommand {
                browser: project(command.browser).map_err(dispatch_error)?,
                action_id: command.action.0,
                action,
            })
            .map_err(dispatch_error)
    }
    fn dispose(&self, id: browser::BrowserId) -> Result<(), browser::BrowserError> {
        self.native
            .dispose(project(id).map_err(dispatch_error)?)
            .map_err(dispatch_error)
    }
    fn cover(&self, id: browser::BrowserId, covered: bool) -> Result<(), browser::BrowserError> {
        self.native
            .cover(project(id).map_err(dispatch_error)?, covered)
            .map_err(dispatch_error)
    }
    fn set_look(&self, scripts: Vec<String>) -> Result<(), browser::BrowserError> {
        self.native.set_look(scripts).map_err(dispatch_error)
    }
    fn shutdown(&self) -> browser::BrowserFuture<'_, ()> {
        Box::pin(async move {
            *self
                .events
                .listener
                .lock()
                .map_err(|_| browser::BrowserError::Stopped)? = None;
            let result = self.native.shutdown();
            if let Err(error) = &result {
                *self
                    .shutdown_error
                    .lock()
                    .map_err(|_| browser::BrowserError::Stopped)? = Some(error.clone());
            }
            result.map_err(dispatch_error)
        })
    }
}
pub(crate) fn parse_url(text: &str) -> Result<Url, SdkError> {
    Url::parse(text).map_err(|e| SdkError::InvalidInput {
        detail: e.to_string(),
    })
}

/// One identity cookie as the school sent it: the response URL and the raw
/// `Set-Cookie` value.
#[derive(Clone, Debug, uniffi::Record)]
pub struct WebCookie {
    pub url: String,
    pub set_cookie: String,
}

/// One cookie as the shell read it from a web store (`NativeWebCookies::read`,
/// `NativeBrowser::apart_cookies`), with every attribute the platform keeps.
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

impl From<WebCookieRead> for app_core::school_session::WebCookieRead {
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

#[cfg(not(feature = "web-cookie-records"))]
impl From<app_core::school_session::WebCookieRead> for WebCookieRead {
    fn from(read: app_core::school_session::WebCookieRead) -> Self {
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

/// The catalog key of the name of the school site `url` belongs to, for the
/// HTTP sign-in sheet's title (`schoolWeb.signIn.title`); `None` for a page
/// of no school site, which shows its host.
#[uniffi::export]
pub fn school_site_name(url: String) -> Option<String> {
    app_core::lifecycle::school_site_name_key(&url).map(str::to_owned)
}

/// Whether a cookie's or a website data record's domain is a school
/// website's, which the shell's `NativeWebCookies::clear` removes.
#[uniffi::export]
pub fn is_school_domain(domain: String) -> bool {
    app_core::school_session::is_school_domain(&domain)
}

/// The addresses whose cookies `NativeBrowser::apart_cookies` answers for a
/// sign-in view of `site`, where the engine is asked by address (Android).
#[cfg(not(feature = "web-cookie-records"))]
#[uniffi::export]
pub fn identity_pages(site: crate::types::SchoolSite) -> Result<Vec<String>, SdkError> {
    let pages = app_core::school_browser::identity_pages(project_input(site)?);
    Ok(pages.iter().map(|page| (*page).to_owned()).collect())
}

/// The cookie a line of Android's `CookieManagerCompat.getCookieInfo` names.
#[cfg(not(feature = "web-cookie-records"))]
#[uniffi::export]
pub fn read_cookie_info(line: String) -> Option<WebCookieRead> {
    app_core::school_session::WebCookieRead::from_cookie_info(&line).map(Into::into)
}

/// Whether a school attachment (`Content-Disposition: attachment`) of
/// `mime` is shown in its view, where the engine's own viewer (a PDF's
/// password field included) opens it, instead of saved.
#[uniffi::export]
pub fn attachment_shown_in_place(mime: String) -> bool {
    app_core::school_browser::attachment_shown_in_place(&mime)
}

/// `NativeWebCookies`, with the methods a feature adds. `uniffi::export` does
/// not read `cfg` on a trait's methods, so the trait is written out per
/// feature set.
macro_rules! native_web_cookies {
    ($($added:tt)*) => {
        /// The shell's web cookie store. Core writes an account's identity
        /// before it opens a school page for the person, and clears every
        /// school website when an account goes. Where the engine keeps
        /// session cookies in memory only (`web-cookie-records`), Core also
        /// reads the school cookies back when a page lands signed in. Core
        /// runs the calls one at a time, in order, and
        /// decides which writes are stale: a shell answers each call once the
        /// platform's completion callback ran, however long that takes, and
        /// never gives up on one itself.
        #[uniffi::export(rust, foreign)]
        #[async_trait::async_trait]
        pub trait NativeWebCookies: Send + Sync {
            /// Writes each cookie with the platform's own `Set-Cookie` parser
            /// for its URL (never rebuilt from properties: that loses a
            /// Domain's leading dot).
            async fn write(&self, cookies: Vec<WebCookie>) -> Result<(), SdkError>;
            $($added)*
            /// Removes every school website's data (`is_school_domain`), both
            /// accounts' alike.
            async fn clear(&self) -> Result<(), SdkError>;
        }
    };
}

#[cfg(feature = "web-cookie-records")]
native_web_cookies! {
    /// Every school website's cookie (`is_school_domain`) the store holds,
    /// session cookies included.
    async fn read(&self) -> Result<Vec<WebCookieRead>, SdkError>;
}
#[cfg(not(feature = "web-cookie-records"))]
native_web_cookies! {}

pub(crate) struct WebCookies(pub Arc<dyn NativeWebCookies>);

impl app_core::school_session::WebCookieSeed for WebCookies {
    fn write(
        &self,
        cookies: Vec<app_core::school_session::WebCookie>,
    ) -> app_core::net::BoxFuture<'_, Result<(), String>> {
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

    #[cfg(feature = "web-cookie-records")]
    fn read(
        &self,
    ) -> app_core::net::BoxFuture<'_, Result<Vec<app_core::school_session::WebCookieRead>, String>>
    {
        Box::pin(async move {
            Ok(self
                .0
                .read()
                .await
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(Into::into)
                .collect())
        })
    }

    fn clear(&self) -> app_core::net::BoxFuture<'_, Result<(), String>> {
        Box::pin(async move { self.0.clear().await.map_err(|error| error.to_string()) })
    }
}

/// One stored workspace object and the provider's opaque change tag for it.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CloudObject {
    pub bytes: Vec<u8>,
    pub tag: String,
}
/// Moves the cloud workspace object's bytes. Core parses the envelope,
/// merges, keeps history and decides which revision a write may replace.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeCloud: Send + Sync {
    fn disconnect(&self, provider: CloudProvider) -> Result<(), SdkError>;
    async fn read(&self, provider: CloudProvider) -> Result<Option<CloudObject>, SdkError>;
    /// `expected` is the tag of the object last read, or none when nothing
    /// existed. Fail with `SdkError::Conflict` when the stored object differs.
    async fn write(
        &self,
        provider: CloudProvider,
        bytes: Vec<u8>,
        expected: Option<String>,
    ) -> Result<(), SdkError>;
}
pub(crate) struct Cloud(Arc<dyn NativeCloud>);
fn cloud_error(e: SdkError) -> DocumentError {
    match e {
        SdkError::Conflict { .. } => DocumentError::Conflict,
        other => DocumentError::Transport(other.to_string()),
    }
}
impl ObjectStore for Cloud {
    fn read<'a>(
        &'a self,
        p: app_core::cloud_sync::CloudProvider,
    ) -> BoxFuture<'a, Option<StoredObject>> {
        Box::pin(async move {
            Ok(self
                .0
                .read(project(p).map_err(cloud_error)?)
                .await
                .map_err(cloud_error)?
                .map(|object| StoredObject {
                    bytes: object.bytes,
                    tag: object.tag,
                }))
        })
    }
    fn write<'a>(
        &'a self,
        p: app_core::cloud_sync::CloudProvider,
        bytes: Vec<u8>,
        expected: Option<String>,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.0
                .write(project(p).map_err(cloud_error)?, bytes, expected)
                .await
                .map_err(cloud_error)
        })
    }
    fn disconnect(&self, p: app_core::cloud_sync::CloudProvider) -> Result<(), DocumentError> {
        self.0
            .disconnect(project(p).map_err(cloud_error)?)
            .map_err(cloud_error)
    }
}
/// iOS's web authentication session. It returns the URL the session ended
/// at, whose scheme is `callback_scheme`; fail with `SdkError::Cancelled`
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

#[cfg(any(target_os = "ios", not(feature = "demo")))]
fn browser_error(error: SdkError) -> OAuthError {
    match error {
        SdkError::Cancelled => OAuthError::Cancelled,
        _ => OAuthError::Browser,
    }
}

#[cfg(target_os = "ios")]
pub(crate) struct BrowserAuth(pub Arc<dyn NativeWebAuthSession>);
#[cfg(all(not(target_os = "ios"), not(feature = "demo")))]
pub(crate) struct BrowserAuth(pub Arc<dyn NativeBrowserOpener>);

#[cfg(target_os = "ios")]
impl app_core::oauth::NativeBrowserAuth for BrowserAuth {
    fn authenticate<'a>(
        &'a self,
        url: &'a Url,
        BrowserCallback::Scheme(scheme): BrowserCallback<'a>,
    ) -> app_core::net::BoxFuture<'a, Result<String, OAuthError>> {
        Box::pin(async move {
            self.0
                .authenticate(url.to_string(), scheme.into())
                .await
                .map_err(browser_error)
        })
    }
    fn cancel(&self) -> app_core::net::BoxFuture<'_, ()> {
        Box::pin(self.0.cancel())
    }
}
#[cfg(all(not(target_os = "ios"), not(feature = "demo")))]
impl app_core::oauth::NativeBrowserAuth for BrowserAuth {
    fn authenticate<'a>(
        &'a self,
        url: &'a Url,
        _: BrowserCallback,
    ) -> app_core::net::BoxFuture<'a, Result<(), OAuthError>> {
        Box::pin(async move {
            self.0
                .open_url(url.to_string())
                .await
                .map_err(browser_error)
        })
    }
}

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
            pkce: Pkce::new(Vault(vault), OAuthClient { id, secret: None })
                .map_err(|e| crate::error::coded(&e))?,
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
            Self::Pkce { pkce, .. } => pkce.authorized().map_err(drive_error),
            #[cfg(not(target_os = "ios"))]
            Self::Tokens { vault, .. } => core::SecretVault::load(vault, VAULT_ACCOUNT)
                .map(|saved| saved.as_deref() == Some(DRIVE_CONNECTED))
                .map_err(drive_error),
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
                core::SecretVault::store(vault, VAULT_ACCOUNT, DRIVE_CONNECTED).map_err(drive_error)
            }
        }
    }
}

fn drive_error(error: impl ToString) -> CloudSyncError {
    CloudSyncError::Transport(error.to_string())
}

#[cfg(not(target_os = "ios"))]
fn sign_in_error(e: SdkError) -> CloudSyncError {
    match e {
        SdkError::Cancelled => CloudSyncError::Cancelled,
        other => drive_error(other),
    }
}

impl DriveAuthorization for DriveAuth {
    fn access_token<'a>(&'a self, _refresh: bool) -> BoxFuture<'a, String> {
        match self {
            #[cfg(target_os = "ios")]
            Self::Pkce { pkce, .. } => pkce.access_token(_refresh),
            // The OS refreshes its own tokens; a background request never shows UI.
            #[cfg(not(target_os = "ios"))]
            Self::Tokens { tokens, .. } => Box::pin(async move {
                tokens
                    .access_token(SCOPE.into(), false)
                    .await
                    .map_err(|error| DocumentError::Transport(error.to_string()))
            }),
        }
    }
    fn disconnect(&self) -> Result<(), DocumentError> {
        match self {
            #[cfg(target_os = "ios")]
            Self::Pkce { pkce, .. } => pkce.disconnect(),
            #[cfg(not(target_os = "ios"))]
            Self::Tokens { tokens, vault } => {
                core::SecretVault::delete(vault, VAULT_ACCOUNT)
                    .map_err(|e| DocumentError::Transport(e.to_string()))?;
                tokens
                    .sign_out()
                    .map_err(|e| DocumentError::Transport(e.to_string()))
            }
        }
    }
}

pub(crate) struct DriveSignIn<'a>(pub Option<&'a DriveAuth>, pub &'a CancellationToken);
impl CloudSignIn for DriveSignIn<'_> {
    fn signed_in(&self, _: app_core::cloud_sync::CloudProvider) -> Result<bool, CloudSyncError> {
        self.0.ok_or_else(no_drive)?.authorized()
    }
    fn sign_in(&self, _: app_core::cloud_sync::CloudProvider) -> CloudFuture<'_, ()> {
        Box::pin(async move { self.0.ok_or_else(no_drive)?.connect(self.1).await })
    }
}
fn no_drive() -> CloudSyncError {
    CloudSyncError::Transport("Google Drive is not available on this device.".into())
}
/// Lets the session keep the `DriveAuth` it signs in with while Drive's
/// store, inside the transport, uses the same one.
pub(crate) struct SharedDrive(pub Arc<DriveAuth>);
impl DriveAuthorization for SharedDrive {
    fn access_token<'a>(&'a self, refresh: bool) -> BoxFuture<'a, String> {
        self.0.access_token(refresh)
    }
    fn disconnect(&self) -> Result<(), DocumentError> {
        self.0.disconnect()
    }
}
/// The queue's transport over the stores this shell has: CloudKit through
/// `NativeCloud`, Drive through Core's REST client.
pub(crate) fn cloud_stores(
    native: Option<Arc<dyn NativeCloud>>,
    drive: Option<Arc<DriveAuth>>,
    name: Option<String>,
) -> Result<DocumentCloud<Providers>, SdkError> {
    let mut stores = Providers::default();
    if let Some(native) = native {
        stores = stores.with(
            app_core::cloud_sync::CloudProvider::Icloud,
            TaggedWorkspace::new(Cloud(native)),
        );
    }
    if let Some(drive) = drive {
        stores = stores.with(
            app_core::cloud_sync::CloudProvider::GoogleDrive,
            GoogleDrive::new(SharedDrive(drive)).map_err(|e| crate::error::coded(&e))?,
        );
    }
    Ok(DocumentCloud::new(stores, name))
}
/// Stands in when the shell has no cloud store: the journal still owns
/// imports, and no provider can be enabled.
pub(crate) struct NoCloud;
impl app_core::cloud_sync::CloudTransport for NoCloud {
    fn disconnect(
        &self,
        _: app_core::cloud_sync::CloudProvider,
    ) -> Result<(), app_core::cloud_sync::CloudSyncError> {
        Ok(())
    }
    fn read_workspace<'a>(
        &'a self,
        _: app_core::cloud_sync::CloudProvider,
    ) -> app_core::cloud_sync::CloudFuture<'a, Option<serde_json::Value>> {
        Box::pin(async { Err(no_cloud()) })
    }
    fn merge_and_push<'a>(
        &'a self,
        _: app_core::cloud_sync::CloudProvider,
        _: &'a serde_json::Value,
        _: &'a str,
    ) -> app_core::cloud_sync::CloudFuture<'a, serde_json::Value> {
        Box::pin(async { Err(no_cloud()) })
    }
    fn versions<'a>(
        &'a self,
        _: app_core::cloud_sync::CloudProvider,
    ) -> app_core::cloud_sync::CloudFuture<'a, Vec<app_core::cloud_sync::CloudVersion>> {
        Box::pin(async { Err(no_cloud()) })
    }
    fn restore_documents<'a>(
        &'a self,
        _: app_core::cloud_sync::CloudProvider,
        _: u64,
    ) -> app_core::cloud_sync::CloudFuture<'a, (serde_json::Value, serde_json::Value)> {
        Box::pin(async { Err(no_cloud()) })
    }
}
fn no_cloud() -> app_core::cloud_sync::CloudSyncError {
    app_core::cloud_sync::CloudSyncError::Transport("No cloud store is installed.".into())
}

/// Keychain location of a `NativeVault` account, shared with the desktop app.
#[derive(Clone, Debug, uniffi::Record)]
pub struct VaultItem {
    pub service: String,
    pub key: String,
    /// Store as an iCloud Keychain / backed-up item rather than device-only.
    pub synchronized: bool,
}

/// The CloudKit record a `NativeCloud` on Apple devices reads and writes,
/// shared with the Mac app.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CloudKitRecord {
    pub container: String,
    pub record_type: String,
    pub record_name: String,
    pub asset_key: String,
}

#[uniffi::export]
pub fn cloudkit_record() -> CloudKitRecord {
    use app_core::cloud_sync::document as d;
    CloudKitRecord {
        container: d::CLOUDKIT_CONTAINER.into(),
        record_type: d::CLOUDKIT_RECORD_TYPE.into(),
        record_name: d::CLOUD_FILE_NAME.into(),
        asset_key: d::CLOUDKIT_ASSET_KEY.into(),
    }
}

/// The page a school site opens at, for "back to this site's start".
#[uniffi::export]
pub fn school_start_url(site: crate::types::SchoolSite) -> Result<String, SdkError> {
    let site: app_core::lifecycle::SchoolSite = project_input(site)?;
    Ok(site.start_url().to_string())
}

#[uniffi::export]
pub fn vault_item(account: String) -> Result<VaultItem, SdkError> {
    let item = core::vault_item(&account).map_err(|e| SdkError::InvalidInput {
        detail: e.to_string(),
    })?;
    Ok(VaultItem {
        service: item.service.into(),
        key: item.key,
        synchronized: item.synchronized,
    })
}

/// One authenticator account read from a setup link or a transfer QR code.
#[derive(Clone, Debug, uniffi::Record)]
pub struct OtpImportAccount {
    pub label: String,
    pub issuer: String,
    /// Sensitive: pass only the chosen account's value to `connectSchool`.
    pub setup: String,
}

#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
pub enum OtpImportError {
    #[error("This is not a supported authenticator QR code.")]
    Invalid,
    /// A multi-page Google Authenticator export; export the school account alone.
    #[error("Export only your school account, then scan its QR code again.")]
    MultiplePages,
    #[error("This account uses an unsupported verification code format.")]
    Unsupported,
}

/// Reads a decoded QR payload or pasted text: an `otpauth://totp` link or a
/// Google Authenticator transfer (`otpauth-migration://`). QR pixels and the
/// camera stay in the shell.
#[uniffi::export]
pub fn import_otp(payload: String) -> Result<Vec<OtpImportAccount>, OtpImportError> {
    use app_core::school_auth::OtpImportError as E;
    app_core::school_auth::import_otp(&payload)
        .map(|accounts| {
            accounts
                .into_iter()
                .map(|a| OtpImportAccount {
                    label: a.label,
                    issuer: a.issuer,
                    setup: a.setup,
                })
                .collect()
        })
        .map_err(|e| match e {
            E::Invalid => OtpImportError::Invalid,
            E::MultiplePages => OtpImportError::MultiplePages,
            E::Unsupported => OtpImportError::Unsupported,
        })
}

/// Reads pasted Matrix text into the 70 cells in row order: letters along
/// rows, or titech-app's export (a JSON array down columns).
#[uniffi::export]
pub fn parse_matrix_text(text: String) -> Result<crate::types::MatrixPaste, SdkError> {
    project(app_core::school_auth::parse_matrix_text(&text)?)
}
