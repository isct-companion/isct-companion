//! The browser port: Core's commands to the shell's school views, what the
//! shell reports about them, and Core's answers about a school page.
use crate::{
    json::{project, project_input},
    ports::web_cookies::WebCookieRead,
    types::{BrowserId, DownloadDisposition, ErrorCode, LoadFailure, PageId},
    SdkError,
};
use app_core::ports as core;
use std::sync::{Arc, Mutex, Weak};
use url::Url;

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
    EvaluateOnPage {
        page: PageId,
        script: String,
    },
}
// Page scripts may contain an OTP seed or a live code; never include them in diagnostics.
impl std::fmt::Debug for BrowserAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Navigate { url } => f.debug_tuple("Navigate").field(url).finish(),
            Self::GoBack => f.write_str("GoBack"),
            Self::GoForward => f.write_str("GoForward"),
            Self::Evaluate { .. } => f.write_str("Evaluate"),
            Self::EvaluateOnPage { page, .. } => {
                f.debug_tuple("EvaluateOnPage").field(page).finish()
            }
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
impl From<NavigationKind> for core::NavigationKind {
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
impl From<core::DenyReason> for DenyReason {
    fn from(reason: core::DenyReason) -> Self {
        use core::DenyReason as R;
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
    listener: Mutex<Option<Weak<dyn core::BrowserListener<app_core::school::SchoolSite>>>>,
}
impl BrowserEvents {
    fn listener(
        &self,
    ) -> Result<Arc<dyn core::BrowserListener<app_core::school::SchoolSite>>, SdkError> {
        self.listener
            .lock()
            .map_err(|_| SdkError::closed())?
            .as_ref()
            .and_then(Weak::upgrade)
            .ok_or_else(SdkError::closed)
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
        self.listener()?.page_loaded(core::PageLoaded {
            page: project_input(page)?,
            cause: cause.map(core::ActionId),
            url: parse_url(&url)?,
        });
        Ok(())
    }
    /// Recheck Core's authorization immediately before native execution.
    pub fn page_script_allowed(
        &self,
        page: PageId,
        action_id: u64,
        url: String,
    ) -> Result<bool, SdkError> {
        Ok(self.listener()?.script_allowed(
            project_input(page)?,
            core::ActionId(action_id),
            &parse_url(&url)?,
        ))
    }
    /// The script's string result, or none if the document changed or evaluation failed.
    pub fn page_script_result(
        &self,
        page: PageId,
        action_id: u64,
        result: Option<String>,
    ) -> Result<(), SdkError> {
        self.listener()?
            .script_result(project_input(page)?, core::ActionId(action_id), result);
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
        self.listener()?.load_failed(core::LoadFailed {
            page: project_input(page)?,
            cause: cause.map(core::ActionId),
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
            core::History {
                back: can_go_back,
                forward: can_go_forward,
            },
        );
        Ok(())
    }
    pub fn navigation(&self, request: NavigationRequest) -> Result<NavigationDecision, SdkError> {
        let decision = self.listener()?.decide_navigation(core::NavigationRequest {
            page: project_input(request.page)?,
            url: parse_url(&request.url)?,
            main_frame: request.main_frame,
            kind: request.kind.into(),
            user_gesture: request.user_gesture,
            elsewhere: request.elsewhere,
        });
        Ok(match decision {
            core::NavigationDecision::Allow => NavigationDecision::Allow,
            core::NavigationDecision::External(url) => {
                NavigationDecision::External { url: url.into() }
            }
            core::NavigationDecision::Deny(reason) => NavigationDecision::Deny {
                reason: reason.into(),
            },
            core::NavigationDecision::SkipEntry => NavigationDecision::SkipEntry,
        })
    }
    pub fn new_window(&self, request: NewWindowRequest) -> Result<NewWindowDecision, SdkError> {
        let decision = self.listener()?.new_window(core::NewWindowRequest {
            opener: project_input(request.opener)?,
            url: parse_url(&request.url)?,
            kind: request.kind.into(),
            user_gesture: request.user_gesture,
            name: request.name,
            features: core::WindowFeatures {
                width: request.width,
                height: request.height,
            },
        });
        Ok(match decision {
            core::NewWindowDecision::Popup(id) => NewWindowDecision::Popup {
                browser: project(id)?,
            },
            core::NewWindowDecision::External(url) => {
                NewWindowDecision::External { url: url.into() }
            }
            core::NewWindowDecision::Deny(reason) => NewWindowDecision::Deny {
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
        self.listener()?.became_download(core::BecameDownload {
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
fn dispatch_error(e: SdkError) -> core::BrowserError {
    core::BrowserError::Dispatch(e.to_string())
}
impl core::Browser<app_core::school::SchoolSite> for Browser {
    fn attach(
        &self,
        listener: Weak<dyn core::BrowserListener<app_core::school::SchoolSite>>,
    ) -> Result<(), core::BrowserError> {
        *self
            .events
            .listener
            .lock()
            .map_err(|_| core::BrowserError::Stopped)? = Some(listener);
        self.native
            .attach(self.events.clone())
            .map_err(dispatch_error)
    }
    fn present(&self, front: Option<core::SchoolWebSurface>) -> Result<(), core::BrowserError> {
        self.native
            .present(project(front).map_err(dispatch_error)?)
            .map_err(dispatch_error)
    }
    fn ensure(&self, id: core::BrowserId, initial: Url) -> Result<(), core::BrowserError> {
        self.native
            .ensure(project(id).map_err(dispatch_error)?, initial.into())
            .map_err(dispatch_error)
    }
    fn ensure_isolated(
        &self,
        id: core::BrowserId,
        initial: Url,
        over: Vec<app_core::school::SchoolSite>,
    ) -> Result<(), core::BrowserError> {
        self.native
            .ensure_apart(
                project(id).map_err(dispatch_error)?,
                initial.into(),
                project(over).map_err(dispatch_error)?,
            )
            .map_err(dispatch_error)
    }
    fn isolated_cookies(
        &self,
        id: core::BrowserId,
    ) -> core::BrowserFuture<'_, Vec<app_core::ports::WebCookieRead>> {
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
    fn dispatch(&self, command: core::BrowserCommand) -> Result<(), core::BrowserError> {
        let action = match command.command {
            core::BrowserAction::Navigate(url) => BrowserAction::Navigate { url: url.into() },
            core::BrowserAction::GoBack => BrowserAction::GoBack,
            core::BrowserAction::GoForward => BrowserAction::GoForward,
            core::BrowserAction::Eval(script) => BrowserAction::Evaluate { script },
            core::BrowserAction::EvalOnPage { page, script } => BrowserAction::EvaluateOnPage {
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
    fn dispose(&self, id: core::BrowserId) -> Result<(), core::BrowserError> {
        self.native
            .dispose(project(id).map_err(dispatch_error)?)
            .map_err(dispatch_error)
    }
    fn cover(&self, id: core::BrowserId, covered: bool) -> Result<(), core::BrowserError> {
        self.native
            .cover(project(id).map_err(dispatch_error)?, covered)
            .map_err(dispatch_error)
    }
    fn set_look(&self, scripts: Vec<String>) -> Result<(), core::BrowserError> {
        self.native.set_look(scripts).map_err(dispatch_error)
    }
    fn shutdown(&self) -> core::BrowserFuture<'_, ()> {
        Box::pin(async move {
            *self
                .events
                .listener
                .lock()
                .map_err(|_| core::BrowserError::Stopped)? = None;
            let result = self.native.shutdown();
            if let Err(error) = &result {
                *self
                    .shutdown_error
                    .lock()
                    .map_err(|_| core::BrowserError::Stopped)? = Some(error.clone());
            }
            result.map_err(dispatch_error)
        })
    }
}

/// The page a school site opens at, for "back to this site's start".
#[uniffi::export]
pub fn school_start_url(site: crate::types::SchoolSite) -> Result<String, SdkError> {
    let site: app_core::school::SchoolSite = project_input(site)?;
    Ok(site.start_url().to_string())
}

/// The catalog key of the name of the school site `url` belongs to, for the
/// HTTP sign-in sheet's title (`schoolWeb.signIn.title`); `None` for a page
/// of no school site, which shows its host.
#[uniffi::export]
pub fn school_site_name(url: String) -> Option<String> {
    app_core::school::school_site_name_key(&url).map(str::to_owned)
}

/// Whether a school attachment (`Content-Disposition: attachment`) of
/// `mime` is shown in its view, where the engine's own viewer (a PDF's
/// password field included) opens it, instead of saved.
#[uniffi::export]
pub fn attachment_shown_in_place(mime: String) -> bool {
    app_core::school::attachment_shown_in_place(&mime)
}

fn parse_url(text: &str) -> Result<Url, SdkError> {
    Url::parse(text).map_err(|e| SdkError::new(ErrorCode::InvalidInput, e))
}
