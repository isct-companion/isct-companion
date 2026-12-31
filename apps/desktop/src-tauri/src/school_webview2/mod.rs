//! Windows school-view host: WebView2's own events hand Core every fact of a
//! request and carry out what it decides, instead of wry's callbacks, which
//! pass only a URL. One handler set serves main views and popups alike.
//!
//! - Navigation: `NavigationStarting` and `FrameNavigationStarting` report
//!   URL, frame, kind (reload, back/forward, redirect) and gesture. WebView2
//!   does not tell a link from a form or say the method, so Windows never
//!   reports `FormResubmit`; F5 and Ctrl+R run the app's Reload (a GET of the
//!   last school page) instead, and a page's own reload of a POST result
//!   gets WebView2's own repost confirmation. `SkipEntry` is applied as a
//!   cancel. wry registers its own `NavigationStarting` for every webview
//!   (tauri always sets a navigation handler) and calls `SetCancel` with its
//!   answer; the order of the two handlers is not documented, so both share
//!   one slot per view (`Slot`) and give the same answer whichever runs
//!   first. A cancelled navigation that loads anyway is logged as an error.
//! - Loads and failures: `NavigationCompleted`. A navigation that became a
//!   download or that the host cancelled is no failure.
//! - History: `HistoryChanged`, and again at every completed navigation.
//! - Popups: `NewWindowRequested` takes a deferral and, on the next turn of
//!   the main loop, hands WebView2 a new child webview of the main window in
//!   the opener's environment, so the POST body and `window.opener` survive.
//!   It covers its site's view inside the web pane: wry puts each new
//!   container on top, so opening order is z-order, and the shell keeps each
//!   popup's frame and visibility with its view (`arrange_popups`).
//!   `window.close()` closes a popup, or forgets a main view.
//! - Page dialogs: `alert()`, `confirm()`, `prompt()` and `beforeunload` as
//!   native dialogs owned by the main window, only for the page Core has in
//!   front (`can_present_ui`) while the window is on screen; any other is
//!   answered at once without accepting, except that a page off screen may
//!   always be left (`dialogs.rs`).
//! - Looks: the sites' looks (`set_look`) are scripts WebView2 runs as each
//!   document is created (`AddScriptToExecuteOnDocumentCreated`), in every
//!   view and popup, before the page's own scripts and first paint.
//! - Files: `<input type=file>` and printing stay WebView2's own (no host
//!   hook exists). Downloads go through tauri's `on_download` for each
//!   webview; a popup Core closes while its file is being written is hidden
//!   and closed when the download ends.
//!
//! Nothing here creates or closes a webview or shows a modal inside a
//! WebView2 callback: that work is posted to the main loop from another
//! thread (`post`), since `run_on_main_thread` called on the main thread
//! runs at once. The COM objects such work needs wait in `PENDING`.

use crate::school_browser_native::{Request, SchoolWebController, SiteHost, WebBounds};
use crate::school_web::{apply_bounds, school_profile, NativeWebview};
use app_core::{
    ports::{
        BrowserId, LoadFailure, NavigationDecision, NavigationKind, NewWindowDecision,
        WindowFeatures,
    },
    school::SchoolSite,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
// `webview2_com::*` brings its one-parameter `Result`; this module means std's.
use std::result::Result;
use tauri::webview::{PlatformWebview, WebviewBuilder};
use tauri::{AppHandle, Manager, WebviewUrl, Wry};
use url::Url;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_F5};

mod dialogs;
use dialogs::show_dialog;

/// Where the popups go: over the view the person sees, at its bounds.
pub(crate) struct Placement {
    pub shown: Option<SchoolSite>,
    pub bounds: WebBounds,
    /// Give the keyboard to the page in front of the view shown.
    pub focus: bool,
}

/// What the shell sends a popup.
pub(crate) enum Command {
    Navigate(Url),
    GoBack,
    GoForward,
    Evaluate(String),
}

/// One answer to one `NavigationStarting`, shared by the host's handler and
/// wry's: whichever runs first leaves its part here, the second takes it.
enum Slot {
    /// wry asked first and allowed; the host's cancel decides.
    Seen,
    /// The host decided first; wry gives the same answer.
    Decided(bool),
}

#[derive(Default)]
struct State {
    slot: Option<(Url, Slot)>,
    /// Main-frame navigations the host cancelled, by `NavigationId`.
    cancelled: HashSet<u64>,
    /// Main-frame navigations under way, for the URL a failure names.
    started: HashMap<u64, Url>,
    /// The view has completed a page.
    had_page: bool,
    /// The current navigation became a download.
    downloading: bool,
    /// Downloads still being written.
    downloads: usize,
    /// Core closed the popup while a download ran: hidden, closed when the
    /// last one ends.
    closing: bool,
    /// The ids WebView2 gave this engine's look scripts (`set_look`).
    look: Vec<String>,
}

/// What the host knew of a navigation when it ended.
struct Ended {
    /// `None` for one that started before the host was installed.
    url: Option<Url>,
    cancelled: bool,
    downloading: bool,
    /// Another load replaced it.
    superseded: bool,
}

impl State {
    fn end(
        &mut self,
        navigation: u64,
        success: bool,
        status: COREWEBVIEW2_WEB_ERROR_STATUS,
    ) -> Ended {
        if success {
            self.had_page = true;
        }
        let cancelled = self.cancelled.remove(&navigation);
        let url = self.started.remove(&navigation);
        Ended {
            url,
            cancelled,
            downloading: self.downloading,
            // WebView2 says "aborted" of a load another one replaced.
            superseded: status == COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
                && !self.started.is_empty(),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Role {
    /// A site's resident view.
    Main,
    /// A view for signing in by hand: no site's main view, though it names
    /// the account's portal.
    SignIn,
    Popup,
}

/// A school view or popup and its engine.
struct Ctx {
    id: BrowserId,
    label: String,
    role: Role,
    host: Rc<SiteHost>,
    webview: NativeWebview,
    controller: ICoreWebView2Controller,
    core: ICoreWebView2,
    environment: ICoreWebView2Environment,
    state: RefCell<State>,
}

/// Work posted to the main loop that needs a callback's COM objects.
enum Pending {
    NewWindow {
        args: ICoreWebView2NewWindowRequestedEventArgs,
        deferral: ICoreWebView2Deferral,
        opener: Weak<Ctx>,
        id: BrowserId,
    },
    Dialog {
        args: ICoreWebView2ScriptDialogOpeningEventArgs,
        deferral: ICoreWebView2Deferral,
        ctx: Weak<Ctx>,
    },
}

thread_local! {
    /// Main views and popups, popups in opening order. Main thread only, as
    /// their engines are.
    static VIEWS: RefCell<Vec<Rc<Ctx>>> = const { RefCell::new(Vec::new()) };
    static PENDING: RefCell<(u64, HashMap<u64, Pending>)> = RefCell::new((0, HashMap::new()));
    /// The sites' looks every view and popup runs (`set_look`), numbered so
    /// a script added for an older set is taken out again when WebView2
    /// answers.
    static LOOK: RefCell<(u64, Vec<String>)> = const { RefCell::new((0, Vec::new())) };
}

/// Puts the sites' looks in place of the earlier ones, in every view and
/// popup open and in those attached later. Runs on the main thread.
pub(crate) fn set_look(scripts: Vec<String>) {
    LOOK.with_borrow_mut(|(generation, look)| {
        *generation += 1;
        *look = scripts;
    });
    for ctx in VIEWS.with_borrow(|views| views.clone()) {
        let old = std::mem::take(&mut ctx.state.borrow_mut().look);
        for id in old {
            // SAFETY: on the main thread, on this engine's own script.
            if let Err(error) = unsafe {
                ctx.core
                    .RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id))
            } {
                log::warn!("[school-web] look not removed: {error}");
            }
        }
        add_look(&ctx);
    }
}

/// Adds the current looks to an engine; they run from its next document on.
fn add_look(ctx: &Rc<Ctx>) {
    let (generation, scripts) = LOOK.with_borrow(Clone::clone);
    for script in scripts {
        let view = Rc::downgrade(ctx);
        let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
            move |result: windows::core::Result<()>, id: String| {
                let Some(ctx) = view.upgrade() else {
                    return Ok(());
                };
                if let Err(error) = result {
                    log::warn!("[school-web] look not added: {error}");
                    return Ok(());
                }
                if LOOK.with_borrow(|(current, _)| *current) == generation {
                    ctx.state.borrow_mut().look.push(id);
                } else {
                    // SAFETY: WebView2 answers on the main thread.
                    unsafe {
                        ctx.core
                            .RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id))
                    }?;
                }
                Ok(())
            },
        ));
        // SAFETY: on the main thread, on this engine.
        if let Err(error) = unsafe {
            ctx.core
                .AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &handler)
        } {
            log::warn!("[school-web] look not added: {error}");
        }
    }
}

fn find(id: BrowserId) -> Option<Rc<Ctx>> {
    VIEWS.with_borrow(|views| views.iter().find(|ctx| ctx.id == id).cloned())
}

fn keep(pending: Pending) -> u64 {
    PENDING.with_borrow_mut(|(next, map)| {
        *next += 1;
        map.insert(*next, pending);
        *next
    })
}

fn take(key: u64) -> Option<Pending> {
    PENDING.with_borrow_mut(|(_, map)| map.remove(&key))
}

/// Runs `work` on the main loop's next turn, never inside the current call.
fn post(app: &AppHandle, work: impl FnOnce() + Send + 'static) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = app.run_on_main_thread(work) {
            log::error!("[school-web] main-thread work not posted: {error}");
        }
    });
}

/// A URL's host for the log: paths and queries carry SSO tokens and personal
/// data, so nothing else of it is written.
fn host_of(url: &Url) -> &str {
    url.host_str().unwrap_or("-")
}

fn string(
    read: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>,
) -> windows::core::Result<String> {
    let mut value = PWSTR::null();
    read(&mut value)?;
    Ok(take_pwstr(value))
}

fn flag(read: impl FnOnce(*mut BOOL) -> windows::core::Result<()>) -> bool {
    let mut value = BOOL::default();
    read(&mut value).is_ok() && value.as_bool()
}

/// Lets wry's own `NavigationStarting` answer as the host does (`Slot`).
pub(crate) fn decided_by_host(builder: WebviewBuilder<Wry>, label: &str) -> WebviewBuilder<Wry> {
    let label = label.to_owned();
    builder.on_navigation(move |url| {
        let Some(ctx) = VIEWS.with_borrow(|views| views.iter().find(|c| c.label == label).cloned())
        else {
            // Nothing navigates before the host is installed.
            return true;
        };
        let mut state = ctx.state.borrow_mut();
        match state.slot.take() {
            Some((decided, Slot::Decided(allow))) if &decided == url => allow,
            _ => {
                state.slot = Some((url.clone(), Slot::Seen));
                true
            }
        }
    })
}

/// Installs the host on a new main view or sign-in view (`apart`), which is
/// still on `about:blank`. Runs on the main thread. A main view an earlier
/// install left (the shell timed out waiting for it) is dropped first.
pub(crate) fn install(
    platform: &PlatformWebview,
    webview: NativeWebview,
    id: BrowserId,
    apart: bool,
    host: SiteHost,
) -> Result<(), String> {
    let role = if apart { Role::SignIn } else { Role::Main };
    VIEWS.with_borrow_mut(|views| {
        views.retain(|ctx| ctx.role != role || ctx.id.site != id.site);
    });
    attach(platform, webview, id, Rc::new(host), role).map_err(|e| e.message())?;
    Ok(())
}

/// Forgets a main view or sign-in view the shell closed.
pub(crate) fn forget(id: BrowserId) {
    VIEWS.with_borrow_mut(|views| views.retain(|ctx| ctx.id != id));
}

/// Registers the handler set on a view's or popup's engine. Script dialogs
/// are the host's from the next document on, so this runs before the first.
fn attach(
    platform: &PlatformWebview,
    webview: NativeWebview,
    id: BrowserId,
    host: Rc<SiteHost>,
    role: Role,
) -> windows::core::Result<Rc<Ctx>> {
    let controller = platform.controller();
    // SAFETY: every call below runs on the main thread, where WebView2 lives,
    // on this webview's own controller and engine.
    let core = unsafe { controller.CoreWebView2() }?;
    unsafe { core.Settings()?.SetAreDefaultScriptDialogsEnabled(false) }?;
    let ctx = Rc::new(Ctx {
        id,
        label: webview.label().to_owned(),
        role,
        host,
        webview,
        controller: controller.clone(),
        core: core.clone(),
        environment: platform.environment(),
        state: RefCell::default(),
    });
    let mut token = 0i64;
    let weak = Rc::downgrade(&ctx);
    unsafe {
        let view = weak.clone();
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let (Some(args), Some(ctx)) = (args, view.upgrade()) {
                    ctx.starting(&args, true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let view = weak.clone();
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let (Some(args), Some(ctx)) = (args, view.upgrade()) {
                    ctx.starting(&args, false)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let view = weak.clone();
        core.add_ContentLoading(
            &ContentLoadingEventHandler::create(Box::new(move |_, args| {
                if let (Some(args), Some(ctx)) = (args, view.upgrade()) {
                    ctx.loading(&args)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let view = weak.clone();
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let (Some(args), Some(ctx)) = (args, view.upgrade()) {
                    ctx.completed(&args)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let view = weak.clone();
        core.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                if let Some(ctx) = view.upgrade() {
                    ctx.report_history();
                }
                Ok(())
            })),
            &mut token,
        )?;
        let view = weak.clone();
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    new_window(&view, args)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let view = weak.clone();
        core.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                if let Some(ctx) = view.upgrade() {
                    ctx.close_requested();
                }
                Ok(())
            })),
            &mut token,
        )?;
        let view = weak.clone();
        core.add_ScriptDialogOpening(
            &ScriptDialogOpeningEventHandler::create(Box::new(move |_, args| {
                if let (Some(args), Some(ctx)) = (args, view.upgrade()) {
                    ctx.dialog_opening(args, view.clone())?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let view = weak;
        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                if let (Some(args), Some(ctx)) = (args, view.upgrade()) {
                    ctx.key_pressed(&args)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    // Before the first document, as the handlers above.
    add_look(&ctx);
    VIEWS.with_borrow_mut(|views| views.push(ctx.clone()));
    Ok(ctx)
}

impl Ctx {
    fn popup(&self) -> bool {
        self.role == Role::Popup
    }

    /// Says so when a navigation the host cancelled loads anyway.
    fn loading(&self, args: &ICoreWebView2ContentLoadingEventArgs) -> windows::core::Result<()> {
        let mut navigation = 0u64;
        // SAFETY: WebView2 calls on the main thread with live arguments.
        unsafe { args.NavigationId(&mut navigation)? };
        if self.state.borrow().cancelled.contains(&navigation) {
            log::error!(
                "[school-web] cancelled navigation ran site={:?} popup={}",
                self.id.site,
                self.popup()
            );
        }
        Ok(())
    }

    /// Holds a page's dialog until the native one, shown on the next turn of
    /// the main loop, is answered.
    fn dialog_opening(
        &self,
        args: ICoreWebView2ScriptDialogOpeningEventArgs,
        ctx: Weak<Ctx>,
    ) -> windows::core::Result<()> {
        // SAFETY: WebView2 calls on the main thread with live arguments.
        let deferral = unsafe { args.GetDeferral()? };
        let key = keep(Pending::Dialog { args, deferral, ctx });
        if let Some(app) = self.host.app() {
            post(&app, move || show_dialog(key));
        }
        Ok(())
    }

    fn starting(
        &self,
        args: &ICoreWebView2NavigationStartingEventArgs,
        main_frame: bool,
    ) -> windows::core::Result<()> {
        // SAFETY: WebView2 calls on the main thread with live arguments.
        let uri = string(|value| unsafe { args.Uri(value) })?;
        let Ok(url) = Url::parse(&uri) else {
            return unsafe { args.SetCancel(true) };
        };
        let kind = navigation_kind(args);
        let decision = self.host.navigation(
            self.id,
            Request {
                url: url.clone(),
                main_frame,
                kind,
                user_gesture: flag(|value| unsafe { args.IsUserInitiated(value) }),
                // A Ctrl-click or middle click arrives as a new window.
                elsewhere: false,
            },
        );
        let allow = match decision {
            NavigationDecision::Allow => true,
            NavigationDecision::External(url) => {
                self.host.open_external(url);
                false
            }
            // WebView2 reports no resubmission through history to skip.
            NavigationDecision::Deny(_) | NavigationDecision::SkipEntry => false,
        };
        if main_frame {
            let mut navigation = 0u64;
            unsafe { args.NavigationId(&mut navigation) }?;
            let mut state = self.state.borrow_mut();
            match state.slot.take() {
                Some((seen, Slot::Seen)) if seen == url => {}
                _ => state.slot = Some((url.clone(), Slot::Decided(allow))),
            }
            if allow {
                state.started.insert(navigation, url);
                state.downloading = false;
            } else {
                state.cancelled.insert(navigation);
                log::info!(
                    "[school-web] navigation cancelled site={:?} popup={} host={}",
                    self.id.site,
                    self.popup(),
                    host_of(&url)
                );
            }
        }
        unsafe { args.SetCancel(!allow) }
    }

    fn completed(
        &self,
        args: &ICoreWebView2NavigationCompletedEventArgs,
    ) -> windows::core::Result<()> {
        let mut navigation = 0u64;
        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
        // SAFETY: WebView2 calls on the main thread with live arguments.
        unsafe {
            args.NavigationId(&mut navigation)?;
            args.WebErrorStatus(&mut status)?;
        }
        let success = flag(|value| unsafe { args.IsSuccess(value) });
        let ended = self.state.borrow_mut().end(navigation, success, status);
        if success {
            if ended.cancelled {
                log::error!(
                    "[school-web] cancelled navigation ran site={:?} popup={}",
                    self.id.site,
                    self.popup()
                );
            }
            let source = string(|value| unsafe { self.core.Source(value) })?;
            if let Ok(source) = Url::parse(&source) {
                self.host.loaded(self.id, source);
            }
        // Only a navigation the host saw start can fail a page: the view's
        // own blank start ran before the host was installed, and a load cut
        // short then would end the web operation waiting for Core's page.
        } else if ended.url.is_some()
            && !ended.cancelled
            && !ended.downloading
            && !ended.superseded
            && status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
        {
            log::info!(
                "[school-web] load failed site={:?} popup={} status={}",
                self.id.site,
                self.popup(),
                status.0
            );
            self.host.failed(
                self.id,
                ended.url,
                failure(status, crate::system_events::online()),
                format!("The page could not be loaded (WebView2 status {}).", status.0),
            );
        }
        self.report_history();
        Ok(())
    }

    fn report_history(&self) {
        // SAFETY: on the main thread, with this webview's live engine.
        let back = flag(|value| unsafe { self.core.CanGoBack(value) });
        let forward = flag(|value| unsafe { self.core.CanGoForward(value) });
        self.host.history(self.id, back, forward);
    }

    /// `window.close()`: wry has already destroyed the container.
    fn close_requested(&self) {
        let Some(app) = self.host.app() else { return };
        let id = self.id;
        let native = self.host.native();
        let popup = self.popup();
        post(&app, move || {
            let Some(native) = native.upgrade() else {
                return;
            };
            if popup {
                close_popup(id);
                native.popup_gone(id);
            } else {
                native.view_closed(id);
            }
        });
    }

    /// F5 and Ctrl+R run the app's Reload: a GET of the last school page,
    /// never a form sent again.
    fn key_pressed(
        &self,
        args: &ICoreWebView2AcceleratorKeyPressedEventArgs,
    ) -> windows::core::Result<()> {
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
        let mut key = 0u32;
        let mut lparam = 0i32;
        // SAFETY: WebView2 calls on the main thread with live arguments;
        // `GetKeyState` reads this thread's keyboard state.
        unsafe {
            args.KeyEventKind(&mut kind)?;
            args.VirtualKey(&mut key)?;
            args.KeyEventLParam(&mut lparam)?;
        }
        let control = unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0;
        let repeat = lparam & (1 << 30) != 0;
        let reload = key == u32::from(VK_F5.0) || (key == u32::from(b'R') && control);
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN || !reload {
            return Ok(());
        }
        unsafe { args.SetHandled(true) }?;
        if repeat {
            return Ok(());
        }
        let Some(app) = self.host.app() else {
            return Ok(());
        };
        let native = self.host.native().upgrade();
        let Some(site) = native.and_then(|native| native.front_site()) else {
            return Ok(());
        };
        tauri::async_runtime::spawn(async move {
            if let Err(error) = app.state::<SchoolWebController>().engine.reload(site) {
                log::warn!("[school-web] reload failed: {error}");
            }
        });
        Ok(())
    }
}

fn navigation_kind(args: &ICoreWebView2NavigationStartingEventArgs) -> NavigationKind {
    // SAFETY: WebView2 calls on the main thread with live arguments.
    if flag(|value| unsafe { args.IsRedirected(value) }) {
        return NavigationKind::Other;
    }
    let mut kind = COREWEBVIEW2_NAVIGATION_KIND::default();
    // Runtime 115 and later say whether this is a reload or a step
    // through history.
    match args
        .cast::<ICoreWebView2NavigationStartingEventArgs3>()
        .and_then(|args| unsafe { args.NavigationKind(&mut kind) })
        .map(|_| kind)
    {
        Ok(COREWEBVIEW2_NAVIGATION_KIND_RELOAD) => NavigationKind::Reload,
        Ok(COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD) => NavigationKind::BackForward,
        _ => NavigationKind::Unknown,
    }
}

/// A coarse reason for a failed load.
fn failure(status: COREWEBVIEW2_WEB_ERROR_STATUS, online: bool) -> LoadFailure {
    match status {
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED if online => LoadFailure::Unreachable,
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => LoadFailure::Offline,
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => LoadFailure::HostNotFound,
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET
        | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
        | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => LoadFailure::Unreachable,
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID => LoadFailure::Insecure,
        _ => LoadFailure::Other,
    }
}

/// Puts Core's answer to a page's new window into effect. A popup is built
/// on the main loop's next turn, under a deferral.
fn new_window(
    opener: &Weak<Ctx>,
    args: ICoreWebView2NewWindowRequestedEventArgs,
) -> windows::core::Result<()> {
    let Some(ctx) = opener.upgrade() else {
        return unsafe { args.SetHandled(true) };
    };
    // SAFETY: WebView2 calls on the main thread with live arguments.
    let uri = string(|value| unsafe { args.Uri(value) })?;
    let Ok(url) = Url::parse(&uri) else {
        return unsafe { args.SetHandled(true) };
    };
    let name = args
        .cast::<ICoreWebView2NewWindowRequestedEventArgs2>()
        .and_then(|args| string(|value| unsafe { args.Name(value) }))
        .ok()
        .filter(|name| !name.is_empty());
    let features = window_features(&args);
    let decision = ctx.host.new_window(
        ctx.id,
        Request {
            url: url.clone(),
            main_frame: true,
            // WebView2 does not say what asked for the window.
            kind: NavigationKind::Unknown,
            user_gesture: flag(|value| unsafe { args.IsUserInitiated(value) }),
            elsewhere: false,
        },
        name,
        features,
    );
    match decision {
        NewWindowDecision::Popup(id) => {
            let deferral = unsafe { args.GetDeferral() }?;
            unsafe { args.SetHandled(true) }?;
            log::info!("[school-web] popup opening site={:?} host={}", id.site, host_of(&url));
            let key = keep(Pending::NewWindow {
                args,
                deferral,
                opener: opener.clone(),
                id,
            });
            if let Some(app) = ctx.host.app() {
                post(&app, move || open_popup(key));
            }
            Ok(())
        }
        NewWindowDecision::External(url) => {
            ctx.host.open_external(url);
            unsafe { args.SetHandled(true) }
        }
        NewWindowDecision::Deny(_) => unsafe { args.SetHandled(true) },
    }
}

/// The size the page asked for, if it did.
fn window_features(args: &ICoreWebView2NewWindowRequestedEventArgs) -> WindowFeatures {
    let mut features = WindowFeatures::default();
    // SAFETY: WebView2 calls on the main thread with live arguments.
    if let Ok(window) = unsafe { args.WindowFeatures() } {
        if flag(|value| unsafe { window.HasSize(value) }) {
            let (mut width, mut height) = (0u32, 0u32);
            if unsafe { window.Width(&mut width).and(window.Height(&mut height)) }.is_ok() {
                features.width = Some(f64::from(width));
                features.height = Some(f64::from(height));
            }
        }
    }
    features
}

/// Builds the popup's webview over the opener's view. The pending request is
/// finished once the webview's engine is reachable (`finish_popup`).
fn open_popup(key: u64) {
    let Some((opener, id)) = PENDING.with_borrow(|(_, map)| match map.get(&key) {
        Some(Pending::NewWindow { opener, id, .. }) => Some((opener.clone(), *id)),
        _ => None,
    }) else {
        return;
    };
    let created = opener
        .upgrade()
        .ok_or_else(|| "The opener closed.".to_string())
        .and_then(|opener| popup_webview(&opener, id));
    let webview = match created {
        Ok(webview) => webview,
        Err(error) => return fail_popup(key, &error),
    };
    let handle = webview.clone();
    if let Err(error) = webview.with_webview(move |platform| finish_popup(key, &platform, handle)) {
        let _ = webview.close();
        fail_popup(key, &error.to_string());
    }
}

fn popup_webview(opener: &Ctx, id: BrowserId) -> Result<NativeWebview, String> {
    let app = opener.host.app().ok_or("The app is closing.")?;
    let main = app
        .get_window("main")
        .ok_or("Main window is unavailable.")?;
    let label = format!("{}-popup-{}", id.site.webview_label(), id.generation);
    let blank = Url::parse("about:blank").map_err(|e| e.to_string())?;
    let native = opener.host.native();
    let builder =
        school_profile(&app, WebviewBuilder::new(&label, WebviewUrl::External(blank)), None)?
            // The opener's environment and profile: one cookie store, and
            // WebView2 loads the request it already started into this webview.
            .with_environment(opener.environment.clone())
            .on_download(move |_, event| {
                crate::school_browser_native::download(&native, id, event)
            });
    let builder = decided_by_host(builder, &label);
    // Out of sight until `arrange_popups` places it over its view.
    main.add_child(builder, tauri::PhysicalPosition::new(0, 0), tauri::PhysicalSize::new(1, 1))
        .map_err(|error| error.to_string())
}

/// Runs inside `Webview::with_webview`, which on the main thread holds the
/// popup's lock in tauri until this returns: whatever moves, shows or closes
/// the popup through tauri waits for the main loop's next turn, or it would
/// wait for that lock forever.
fn finish_popup(key: u64, platform: &PlatformWebview, webview: NativeWebview) {
    let app = webview.app_handle().clone();
    let close = |webview: NativeWebview| {
        post(&app, move || {
            let _ = webview.close();
        });
    };
    let Some(Pending::NewWindow { args, deferral, opener, id }) = take(key) else {
        return close(webview);
    };
    let Some(opener) = opener.upgrade() else {
        close(webview);
        return complete_popup(&args, &deferral, None);
    };
    let ctx = match attach(platform, webview.clone(), id, opener.host.clone(), Role::Popup) {
        Ok(ctx) => ctx,
        Err(error) => {
            log::error!("[school-web] popup host unavailable: {}", error.message());
            close(webview);
            complete_popup(&args, &deferral, None);
            opener.host.popup_closed(id);
            return;
        }
    };
    // SAFETY: on the main thread, with both webviews' live controllers.
    unsafe {
        let mut zoom = 1.0;
        if opener.controller.ZoomFactor(&mut zoom).is_ok() {
            let _ = ctx.controller.SetZoomFactor(zoom);
        }
    }
    complete_popup(&args, &deferral, Some(&ctx.core));
    ctx.host.history(id, false, false);
    let native = ctx.host.native();
    post(&app, move || {
        if let Some(native) = native.upgrade() {
            arrange_popups(native.placement(true));
        }
    });
}

fn complete_popup(
    args: &ICoreWebView2NewWindowRequestedEventArgs,
    deferral: &ICoreWebView2Deferral,
    popup: Option<&ICoreWebView2>,
) {
    // SAFETY: on the main thread, with the request's own arguments; WebView2
    // takes `NewWindow` over `Handled`.
    unsafe {
        if let Some(popup) = popup {
            if let Err(error) = args.SetNewWindow(popup) {
                log::error!("[school-web] popup not handed over: {}", error.message());
            }
        }
        let _ = args.SetHandled(true);
        let _ = deferral.Complete();
    }
}

fn fail_popup(key: u64, error: &str) {
    log::error!("[school-web] popup could not be created: {error}");
    if let Some(Pending::NewWindow { args, deferral, opener, id }) = take(key) {
        complete_popup(&args, &deferral, None);
        if let Some(opener) = opener.upgrade() {
            opener.host.popup_closed(id);
        }
    }
}

/// Puts every popup over its site's view, in opening order, or out of
/// sight. A popup whose page closed it is already gone and is skipped.
pub(crate) fn arrange_popups(placement: Placement) {
    let popups: Vec<_> =
        VIEWS.with_borrow(|views| views.iter().filter(|ctx| ctx.popup()).cloned().collect());
    let mut front = None;
    for ctx in popups {
        let shown = placement.shown == Some(ctx.id.site) && !ctx.state.borrow().closing;
        let placed = if shown {
            front = Some(ctx.clone());
            apply_bounds(&ctx.webview, placement.bounds)
                .and_then(|_| ctx.webview.show().map_err(|e| e.to_string()))
        } else {
            ctx.webview.hide().map_err(|e| e.to_string())
        };
        if let Err(error) = placed {
            log::warn!("[school-web] popup not placed site={:?}: {error}", ctx.id.site);
        }
    }
    if let (true, Some(front)) = (placement.focus, front) {
        let _ = front.webview.set_focus();
    }
}

/// Takes a popup off the screen and out of the registry; one still writing a
/// download is hidden and closed when it ends.
pub(crate) fn close_popup(id: BrowserId) {
    let Some(ctx) = find(id).filter(|ctx| ctx.popup()) else {
        return;
    };
    let downloading = {
        let mut state = ctx.state.borrow_mut();
        state.closing = true;
        state.downloads > 0
    };
    if downloading {
        let _ = ctx.webview.hide();
    } else {
        VIEWS.with_borrow_mut(|views| views.retain(|open| open.id != id));
        if let Err(error) = ctx.webview.close() {
            log::warn!("[school-web] popup close: {error}");
        }
    }
    log::info!("[school-web] popup closed site={:?}", id.site);
}

/// Sets the zoom of `site`'s popups, as the app's zoom sets the view's.
pub(crate) fn zoom_popups(site: SchoolSite, scale: f64) {
    VIEWS.with_borrow(|views| {
        for ctx in views
            .iter()
            .filter(|ctx| ctx.popup() && ctx.id.site == site)
        {
            // SAFETY: on the main thread, with the popup's live controller.
            let _ = unsafe { ctx.controller.SetZoomFactor(scale) };
        }
    });
}

/// A command for a popup, if it is still open.
pub(crate) fn popup_command(id: BrowserId, command: Command) {
    let Some(ctx) = find(id) else { return };
    // SAFETY: on the main thread, with the popup's live engine.
    let _ = match command {
        Command::Navigate(url) => unsafe { ctx.core.Navigate(&HSTRING::from(url.as_str())) },
        Command::GoBack => unsafe { ctx.core.GoBack() },
        Command::GoForward => unsafe { ctx.core.GoForward() },
        Command::Evaluate(script) => {
            let _ = ctx.webview.eval(script);
            return;
        }
    };
}

/// Steps a main view through the engine's own history. Runs on the main
/// thread (`Webview::with_webview`).
pub(crate) fn step(controller: &ICoreWebView2Controller, back: bool) {
    // SAFETY: on the main thread, with the view's live controller.
    let _ = unsafe {
        controller.CoreWebView2().and_then(|core| {
            if back {
                core.GoBack()
            } else {
                core.GoForward()
            }
        })
    };
}

/// A download of `id`'s was accepted: the navigation it ends is no failure,
/// and Core hears that the page became a file.
pub(crate) fn download_started(id: BrowserId) {
    let Some(ctx) = find(id) else { return };
    let had_page = {
        let mut state = ctx.state.borrow_mut();
        state.downloading = true;
        state.downloads += 1;
        state.had_page
    };
    log::info!(
        "[school-web] became a download site={:?} popup={} had_page={had_page}",
        id.site,
        ctx.popup()
    );
    ctx.host.became_download(id, had_page, false);
}

/// A download of `id`'s ended; a popup Core closed meanwhile goes now.
pub(crate) fn download_finished(id: BrowserId) {
    let Some(ctx) = find(id) else { return };
    let close = {
        let mut state = ctx.state.borrow_mut();
        state.downloads = state.downloads.saturating_sub(1);
        state.closing && state.downloads == 0
    };
    if close {
        VIEWS.with_borrow_mut(|views| views.retain(|open| open.id != id));
        let _ = ctx.webview.close();
    }
}
