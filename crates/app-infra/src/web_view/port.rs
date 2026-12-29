//! The port a shell implements over its platform's web engine, and the values
//! that cross it.

use super::WebCookieRead;
use serde::{Deserialize, Serialize};
use std::{future::Future, pin::Pin, sync::Weak};
use url::Url;

/// A generation of a site's view. A popup carries its opener's site and a
/// generation of its own.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserId<S> {
    pub site: S,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct ActionId(pub u64);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageId<S> {
    pub browser: BrowserId<S>,
    pub sequence: u64,
}

#[derive(Clone, Eq, PartialEq)]
pub enum BrowserAction<S> {
    /// Also a reload: it opens the page again with a GET. The engine is never
    /// asked to reload, since that would send a form twice.
    Navigate(Url),
    /// The engine's own history; a resubmission on the way is a
    /// `NavigationKind::FormResubmit { from_history: true }`.
    GoBack,
    GoForward,
    Eval(String),
    /// Evaluate on this exact main document, once `script_allowed` agrees,
    /// and report its JSON string value (`script_result`).
    EvalOnPage {
        page: PageId<S>,
        script: PageScript,
    },
}

impl<S> BrowserAction<S> {
    pub fn navigates(&self) -> bool {
        matches!(self, Self::Navigate(_) | Self::GoBack | Self::GoForward)
    }
}

/// A script that can contain a secret, so it has no `Debug`.
#[derive(Clone, Eq, PartialEq)]
pub struct PageScript(pub String);

impl<S: std::fmt::Debug> std::fmt::Debug for BrowserAction<S> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Navigate(url) => formatter.debug_tuple("Navigate").field(url).finish(),
            Self::GoBack => formatter.write_str("GoBack"),
            Self::GoForward => formatter.write_str("GoForward"),
            Self::Eval(_) => formatter.write_str("Eval"),
            Self::EvalOnPage { page, .. } => {
                formatter.debug_tuple("EvalOnPage").field(page).finish()
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrowserCommand<S> {
    pub browser: BrowserId<S>,
    pub action: ActionId,
    pub command: BrowserAction<S>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageLoaded<S> {
    pub page: PageId<S>,
    pub cause: Option<ActionId>,
    pub url: Url,
}

/// Whether a view's or popup's own history can step back or forward from
/// the page it shows. Neither until the host reports otherwise.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct History {
    pub back: bool,
    pub forward: bool,
}

/// Why a main-frame load failed, coarse enough for every engine to map its
/// own error codes onto.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "SchoolLoadFailure"))]
#[serde(rename_all = "kebab-case")]
pub enum LoadFailure {
    /// Superseded or cancelled by policy; never shown.
    Cancelled,
    /// The device has no network.
    Offline,
    /// The name does not resolve (a private network's host from outside it).
    HostNotFound,
    /// No answer in time, or the connection was refused.
    Unreachable,
    /// The secure connection failed: certificate, TLS, or App Transport
    /// Security refusing plain HTTP.
    Insecure,
    /// Plain HTTP the caller's rules kept out of the view.
    Cleartext,
    Other,
}

/// A main-frame load in a view that did not finish. Hosts report every one
/// but cancellations of their own; the caller decides what is shown.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadFailed<S> {
    pub page: PageId<S>,
    pub cause: Option<ActionId>,
    pub url: Option<Url>,
    pub reason: LoadFailure,
    /// The engine's own description, for logs only.
    pub message: String,
}

/// A load that failed, until its view or popup shows a later page, is sent
/// somewhere, closes, or fails again.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "SchoolWebFailure"))]
#[serde(rename_all = "camelCase")]
pub struct FailedLoad {
    /// The address it was going to, offered for Retry and Open in browser.
    pub url: Option<String>,
    pub reason: LoadFailure,
}

/// How the web engine came to start a navigation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NavigationKind {
    Link,
    FormSubmit,
    BackForward,
    Reload,
    /// The engine is about to send an earlier form again: reloading a POST
    /// result (`from_history: false`) or returning to one through history.
    FormResubmit {
        from_history: bool,
    },
    Other,
    /// The host's engine does not say.
    Unknown,
}

/// Everything the host knows about a frame navigation before it starts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NavigationRequest<S> {
    /// The view asking, with the last page it reported.
    pub page: PageId<S>,
    pub url: Url,
    pub main_frame: bool,
    pub kind: NavigationKind,
    pub user_gesture: bool,
    /// The person asked for it somewhere else, as a browser opens a new tab:
    /// a link ⌘-clicked or middle-clicked. Hosts whose input has no such
    /// gesture (touch) never set it.
    pub elsewhere: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowFeatures {
    pub width: Option<f64>,
    pub height: Option<f64>,
}

/// A window a page asks for (`window.open`, `target=_blank`, a form posted to
/// a named window). The host has the real request and the opener; the caller
/// only decides whether the window exists.
#[derive(Clone, Debug, PartialEq)]
pub struct NewWindowRequest<S> {
    /// The opener view, with the last page it reported.
    pub opener: PageId<S>,
    /// The first URL; `about:blank` for `window.open('')`.
    pub url: Url,
    pub kind: NavigationKind,
    pub user_gesture: bool,
    /// The target window name (`_blank` or a page-chosen name), when given.
    pub name: Option<String>,
    pub features: WindowFeatures,
}

/// What became of a navigation the engine turned into a download.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DownloadDisposition {
    /// A file the engine can display (a PDF sent as an attachment), fetched
    /// and then shown in the view it was meant for.
    Shown,
    /// A file saved to the device.
    Saved,
}

/// A view's or popup's navigation became a download.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BecameDownload<S> {
    /// The view or popup whose navigation it was, with its last page.
    pub page: PageId<S>,
    /// Whether it had committed a page before; a popup opened for the file
    /// has not.
    pub had_page: bool,
    pub disposition: DownloadDisposition,
}

/// Why a navigation or new window was refused. Every refusal is logged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DenyReason {
    /// The view (or its opener) is gone or was replaced.
    Closed,
    /// A hidden site tried to open another window or app.
    Background,
    /// Plain HTTP the person did not ask for. Nothing relaxes ATS or
    /// cleartext rules; a link the person follows goes to the system browser.
    Cleartext,
    /// User name or password inside the URL.
    Credentials,
    /// A scheme no view loads (`file:`, `javascript:`, top-level `data:`).
    Scheme,
    /// The engine was about to send an earlier form again.
    Resubmission,
    /// The opener already has as many popups as a view may hold.
    TooManyPopups,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NavigationDecision {
    Allow,
    /// Cancel; the system browser opens the URL.
    External(Url),
    /// Cancel.
    Deny(DenyReason),
    /// Cancel this back/forward resubmission, then step past the entry that
    /// would have resent its form, in the same direction.
    SkipEntry,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NewWindowDecision<S> {
    /// Create the window from the engine's own request and configuration
    /// (so the POST body and `window.opener` survive) and report everything
    /// that happens in it under this id. It is a child of the opener.
    Popup(BrowserId<S>),
    /// Refuse the window; the system browser opens the URL.
    External(Url),
    Deny(DenyReason),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Surface<S> {
    pub site: S,
    pub id: String,
}

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum BrowserError {
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Dispatch(String),
    #[error("The web views have stopped.")]
    Stopped,
}

impl app_rules::error::Coded for BrowserError {
    fn code(&self) -> app_rules::error::ErrorCode {
        use app_rules::error::ErrorCode as C;
        match self {
            Self::Unavailable(_) => C::Unavailable,
            Self::Dispatch(_) => C::Platform,
            Self::Stopped => C::Stopped,
        }
    }
}

pub type BrowserFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BrowserError>> + Send + 'a>>;

/// Native views dispatch commands on their required UI thread. Successful
/// return means accepted for dispatch; completion arrives through the listener.
pub trait Browser<S>: Send + Sync {
    fn attach(&self, listener: Weak<dyn BrowserListener<S>>) -> Result<(), BrowserError>;
    /// Enqueue a presentation on the UI transport, without calling the listener back.
    fn present(&self, front: Option<Surface<S>>) -> Result<(), BrowserError>;
    /// Creates `browser` at `initial` over the shared store.
    fn ensure(&self, browser: BrowserId<S>, initial: Url) -> Result<(), BrowserError>;
    /// Creates `browser` at `initial` over an isolated store: empty when the
    /// first page loads, used by this view alone, and gone with everything in
    /// it once the view is disposed. Until then the view is shown in the place
    /// of the views of the sites `over`, popups included; covered, none of
    /// them shows.
    ///
    /// - WebKit: a non-persistent `WKWebsiteDataStore`, in memory.
    /// - WebView2: an InPrivate profile, in memory. InPrivate views of one
    ///   data directory share their store, so the host gives each such view a
    ///   directory of its own.
    /// - Android: a WebView profile, which is on disk and cannot be deleted
    ///   once used, so the host empties it before the first page and as the
    ///   view goes. A WebView without `MULTI_PROFILE` has no second store and
    ///   answers with an error.
    fn ensure_isolated(
        &self,
        browser: BrowserId<S>,
        initial: Url,
        over: Vec<S>,
    ) -> Result<(), BrowserError>;
    /// The cookies in the isolated store of `browser`. A platform that reads
    /// its store one address at a time answers for the addresses it knows.
    fn isolated_cookies(&self, browser: BrowserId<S>) -> BrowserFuture<'_, Vec<WebCookieRead>>;
    fn dispatch(&self, command: BrowserCommand<S>) -> Result<(), BrowserError>;
    fn dispose(&self, browser: BrowserId<S>) -> Result<(), BrowserError>;
    /// Takes a view, with the popups over it, out of sight and out of the
    /// input layer (`covered`), or gives it back. The surface shows a panel of
    /// its own in its place.
    fn cover(&self, browser: BrowserId<S>, covered: bool) -> Result<(), BrowserError>;
    /// The scripts every view and popup runs at the start of each document,
    /// in the main frame, before the page's own scripts and its first paint
    /// (how its sites look). They replace the ones sent before, in the views
    /// and popups open now and in those created later; an empty list runs
    /// nothing. A page already open keeps what it ran: the caller reloads the
    /// ones a change reaches.
    fn set_look(&self, scripts: Vec<String>) -> Result<(), BrowserError>;
    fn shutdown(&self) -> BrowserFuture<'_, ()>;
}

pub trait BrowserListener<S>: Send + Sync {
    /// May this live view or popup ask the person for input right now?
    fn can_present_ui(&self, browser: BrowserId<S>) -> bool;
    fn page_loaded(&self, event: PageLoaded<S>);
    /// Whether the script of an `EvalOnPage` may run now: rechecked at native
    /// execution time, after any queued visibility or navigation changes. A
    /// result is reported even when evaluation fails.
    fn script_allowed(&self, page: PageId<S>, action: ActionId, url: &Url) -> bool;
    fn script_result(&self, page: PageId<S>, action: ActionId, result: Option<String>);
    fn load_failed(&self, event: LoadFailed<S>);
    /// The engine's history of a view or popup may have changed: a page
    /// committed or finished, or a popup was created (none yet).
    fn history_changed(&self, browser: BrowserId<S>, history: History);
    fn decide_navigation(&self, request: NavigationRequest<S>) -> NavigationDecision;
    fn new_window(&self, request: NewWindowRequest<S>) -> NewWindowDecision<S>;
    /// A navigation became a download. The caller closes a popup that is left
    /// with nothing to show (`dispose`).
    fn became_download(&self, event: BecameDownload<S>);
    /// A view or popup is gone: closed by its page (`window.close`), by the
    /// person, by `dispose`, or never created.
    fn closed(&self, browser: BrowserId<S>);
}
