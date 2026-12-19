use super::DenyReason;
use app_rules::school::site::SchoolSite;
use serde::{Deserialize, Serialize};
use std::{future::Future, pin::Pin, sync::Weak};
use url::Url;

/// A view generation. A popup carries its opener's site and a generation of
/// its own.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserId {
    pub site: SchoolSite,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct ActionId(pub u64);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageId {
    pub browser: BrowserId,
    pub sequence: u64,
}

#[derive(Clone, Eq, PartialEq)]
pub enum BrowserAction {
    /// Also the App's Reload: Core opens the last page again with a GET and
    /// never asks the engine to reload, so the App never sends a form twice.
    Navigate(Url),
    /// The engine's own history; a resubmission on the way is a
    /// `NavigationKind::FormResubmit { from_history: true }`.
    GoBack,
    GoForward,
    Eval(String),
    /// Evaluate on this exact main document and return its JSON string value.
    EvalOtp {
        page: PageId,
        script: OtpScript,
    },
}

/// The enrollment script can contain a secret or a time-limited code.
#[derive(Clone, Eq, PartialEq)]
pub struct OtpScript(pub String);

impl std::fmt::Debug for BrowserAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Navigate(url) => formatter.debug_tuple("Navigate").field(url).finish(),
            Self::GoBack => formatter.write_str("GoBack"),
            Self::GoForward => formatter.write_str("GoForward"),
            Self::Eval(_) => formatter.write_str("Eval"),
            Self::EvalOtp { page, .. } => formatter.debug_tuple("EvalOtp").field(page).finish(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrowserCommand {
    pub browser: BrowserId,
    pub action: ActionId,
    pub command: BrowserAction,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageLoaded {
    pub page: PageId,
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
#[serde(rename_all = "kebab-case")]
pub enum LoadFailure {
    /// Superseded or cancelled by policy; never shown.
    Cancelled,
    /// The device has no network.
    Offline,
    /// The name does not resolve (often a campus-only host off VPN).
    HostNotFound,
    /// No answer in time, or the connection was refused.
    Unreachable,
    /// The secure connection failed: certificate, TLS, or App Transport
    /// Security refusing plain HTTP.
    Insecure,
    /// Plain HTTP the rule table kept out of the view.
    Cleartext,
    Other,
}

/// A main-frame load in a view that did not finish. Hosts report every one
/// but cancellations of their own; Core decides what is shown.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadFailed {
    pub page: PageId,
    pub cause: Option<ActionId>,
    pub url: Option<Url>,
    pub reason: LoadFailure,
    /// The engine's own description, for logs only.
    pub message: String,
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
pub struct NavigationRequest {
    /// The view asking, with the last page it reported.
    pub page: PageId,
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
/// a named window). The host has the real request and the opener; Core only
/// decides whether the window exists.
#[derive(Clone, Debug, PartialEq)]
pub struct NewWindowRequest {
    /// The opener view, with the last page it reported.
    pub opener: PageId,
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
pub struct BecameDownload {
    /// The view or popup whose navigation it was, with its last page.
    pub page: PageId,
    /// Whether it had committed a page before; a popup opened for the file
    /// has not.
    pub had_page: bool,
    pub disposition: DownloadDisposition,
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
pub enum NewWindowDecision {
    /// Create the window from the engine's own request and configuration
    /// (so the POST body and `window.opener` survive) and report everything
    /// that happens in it under this id. It is a child of the opener.
    Popup(BrowserId),
    /// Refuse the window; the system browser opens the URL.
    External(Url),
    Deny(DenyReason),
}

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum BrowserError {
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Dispatch(String),
    #[error("The school browser has stopped.")]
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
pub trait SchoolBrowser: Send + Sync {
    fn attach(&self, listener: Weak<dyn SchoolBrowserListener>) -> Result<(), BrowserError>;
    /// Enqueue a presentation on the UI transport, without calling back into Core.
    fn present(&self, front: Option<super::SchoolWebSurface>) -> Result<(), BrowserError>;
    fn ensure(&self, browser: BrowserId, initial: Url) -> Result<(), BrowserError>;
    /// Creates `browser` at `initial` with a store of its own, empty, for
    /// the person to sign in by hand in. Until it is disposed, and what its
    /// store holds with it, it is shown in the place of the views of the
    /// sites `over`, popups included; covered, none of them shows. An engine
    /// that cannot keep a second store answers with an error, and the person
    /// signs in on the page itself.
    fn ensure_apart(
        &self,
        browser: BrowserId,
        initial: Url,
        over: Vec<SchoolSite>,
    ) -> Result<(), BrowserError>;
    /// The school websites' cookies in the store `ensure_apart` made, those
    /// of the account's identity at least.
    fn apart_cookies(
        &self,
        browser: BrowserId,
    ) -> BrowserFuture<'_, Vec<crate::session::WebCookieRead>>;
    fn dispatch(&self, command: BrowserCommand) -> Result<(), BrowserError>;
    fn dispose(&self, browser: BrowserId) -> Result<(), BrowserError>;
    /// Takes a view, with the popups over it, out of sight and out of the
    /// input layer while Core signs it in (`covered`), or gives it back.
    /// The surface shows Core's sign-in panel in its place.
    fn cover(&self, browser: BrowserId, covered: bool) -> Result<(), BrowserError>;
    /// The scripts every view and popup runs at the start of each document,
    /// in the main frame, before the page's own scripts and its first paint
    /// (the sites' looks). They replace the ones sent before, in the views
    /// and popups open now and in those created later; an empty list runs
    /// nothing. A page already open keeps what it ran: Core reloads the ones
    /// a change reaches.
    fn set_look(&self, scripts: Vec<String>) -> Result<(), BrowserError>;
    fn shutdown(&self) -> BrowserFuture<'_, ()>;
}

pub trait SchoolBrowserListener: Send + Sync {
    /// May this live view or popup ask the person for input right now?
    fn can_present_ui(&self, browser: BrowserId) -> bool;
    fn page_loaded(&self, event: PageLoaded);
    /// Recheck at native execution time, after any queued visibility or
    /// navigation changes. A result is reported even when evaluation fails.
    fn otp_script_allowed(&self, page: PageId, action: ActionId, url: &Url) -> bool;
    fn otp_script_result(&self, page: PageId, action: ActionId, result: Option<String>);
    fn load_failed(&self, event: LoadFailed);
    /// The engine's history of a view or popup may have changed: a page
    /// committed or finished, or a popup was created (none yet).
    fn history_changed(&self, browser: BrowserId, history: History);
    fn decide_navigation(&self, request: NavigationRequest) -> NavigationDecision;
    fn new_window(&self, request: NewWindowRequest) -> NewWindowDecision;
    /// A navigation became a download. Core closes a popup that is left
    /// with nothing to show (`dispose`).
    fn became_download(&self, event: BecameDownload);
    /// A view or popup is gone: closed by its page (`window.close`), by the
    /// person, by `dispose`, or never created.
    fn closed(&self, browser: BrowserId);
}
