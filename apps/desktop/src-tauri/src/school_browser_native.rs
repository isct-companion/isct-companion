//! Native school-view transport and presentation. Core owns every domain transition.
/// The platform's school-view host: the engine's own delegates or event
/// handlers, and the popups they open.
#[cfg(target_os = "macos")]
use crate::school_webkit as host;
#[cfg(windows)]
use crate::school_webview2 as host;
use crate::{
    lifecycle::SchoolSite,
    school_web::{apply_bounds, create_webview, NativeWebview},
};
use app_core::{runtime_tasks::RuntimeTasks, school_browser::*};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::mpsc;
use url::Url;

pub(crate) use app_core::school_browser::SchoolWebResult;
#[cfg(target_os = "macos")]
pub(crate) const SCHOOL_DATA_STORE: [u8; 16] = [
    0x63, 0x61, 0x6d, 0x70, 0x75, 0x73, 0x2d, 0x6c, 0x69, 0x66, 0x65, 0x2d, 0x77, 0x65, 0x62, 0x31,
];
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SchoolWebPolicy {
    pub restore_across_restarts: bool,
}
/// A school view's rectangle in the main window's client area: physical
/// pixels on Windows, logical points on macOS (`school-web-bounds.ts`,
/// `school_web::apply_bounds`).
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(crate) struct WebBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Default for WebBounds {
    fn default() -> Self {
        Self {
            x: 72.,
            y: 60.,
            width: 900.,
            height: 620.,
        }
    }
}
impl WebBounds {
    pub(crate) fn sanitized(self) -> Self {
        let clamp = |n: f64| {
            if n.is_finite() {
                n.clamp(0., 20_000.)
            } else {
                0.
            }
        };
        Self {
            x: clamp(self.x),
            y: clamp(self.y),
            width: clamp(self.width).max(1.),
            height: clamp(self.height).max(1.),
        }
    }
}
/// What wry reports for a main view. Navigation and windows go through the
/// platform host instead (`school_webkit/mod.rs`, `school_webview2/mod.rs`),
/// which on Windows also reports loads: WebView2 completes a failed
/// navigation like a successful one, and only the host can tell them apart.
#[derive(Clone)]
pub(crate) struct ViewCallbacks {
    #[cfg(target_os = "macos")]
    pub loaded: Arc<dyn Fn(&str) + Send + Sync>,
    pub download: Arc<dyn Fn(tauri::webview::DownloadEvent<'_>) -> bool + Send + Sync>,
}

/// A navigation as the engine describes it, before the shell adds the page.
pub(crate) struct Request {
    pub url: Url,
    pub main_frame: bool,
    pub kind: NavigationKind,
    pub user_gesture: bool,
    /// A link ⌘-clicked or middle-clicked, which a browser opens in a new tab.
    /// WebView2 reports these as new windows instead.
    pub elsewhere: bool,
}
struct View {
    id: BrowserId,
    native: NativeWebview,
    page: Arc<AtomicU64>,
    /// The WebKit host's shims for this view.
    #[cfg(target_os = "macos")]
    _host: Option<crate::school_webkit::DelegateHandle>,
}
/// A popup Core registered as a child of a view. Its web view lives with the
/// platform host, on the main thread.
struct PopupRecord {
    page: AtomicU64,
}
/// A view with a store of its own for signing in by hand
/// (`SchoolBrowser::ensure_apart`), from when Core asks for it.
#[cfg(target_os = "macos")]
struct Apart {
    /// The sites it stands in for.
    over: Vec<SchoolSite>,
    view: Option<View>,
}
#[derive(Default)]
struct Presentation {
    views: HashMap<SchoolSite, View>,
    #[cfg(target_os = "macos")]
    apart: HashMap<BrowserId, Apart>,
    popups: HashMap<BrowserId, PopupRecord>,
    visible: Option<SchoolSite>,
    /// Views Core is signing in: out of sight and out of input, Core's
    /// panel in their place (`SchoolBrowser::cover`).
    covered: std::collections::HashSet<BrowserId>,
    bounds: WebBounds,
    /// The zoom the surface last set, for a sign-in view, which opens by
    /// itself.
    #[cfg(target_os = "macos")]
    zoom: Option<f64>,
}
impl Presentation {
    /// The view the person sees, popups over it included.
    fn shown(&self) -> Option<BrowserId> {
        let site = self.visible?;
        #[cfg(target_os = "macos")]
        let apart = self
            .apart
            .iter()
            .find(|(_, apart)| apart.over.contains(&site));
        #[cfg(target_os = "macos")]
        if let Some((id, _)) = apart {
            return (!self.covered.contains(id)).then_some(*id);
        }
        let view = self.views.get(&site)?;
        (!self.covered.contains(&view.id)).then_some(view.id)
    }
    /// The main view or sign-in view `id`.
    fn view(&self, id: BrowserId) -> Option<&View> {
        #[cfg(target_os = "macos")]
        if let Some(apart) = self.apart.get(&id) {
            return apart.view.as_ref();
        }
        self.views.get(&id.site).filter(|view| view.id == id)
    }
}

fn place_view(view: &NativeWebview, shown: bool, bounds: WebBounds) -> Result<(), String> {
    if shown {
        apply_bounds(view, bounds)?;
        view.show().map_err(|e| e.to_string())?;
        let _ = view.set_focus();
    } else {
        view.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Views are placed, shown and hidden on the queue alone, each time from the
/// state of then: two threads doing so could each leave what the other's
/// older state said. (`hide_all` hides at once as well; what it queues comes
/// last.)
enum Operation {
    Present,
    /// The pane moved or changed size.
    Place,
    Ensure(BrowserId, Url),
    Dispatch(BrowserCommand),
    Dispose(BrowserId),
    Look(Vec<String>),
    /// A main view, the way into the school views' cookie store
    /// (`school_cookies`), answered in queue order: after every view Core
    /// asked for before it exists.
    #[cfg(windows)]
    Store(tokio::sync::oneshot::Sender<Option<NativeWebview>>),
}
/// This queue serializes native dispatch only. It has no login/pull/session policy.
pub(crate) struct NativeBrowser {
    app: Mutex<Option<AppHandle>>,
    listener: Mutex<Option<Weak<dyn SchoolBrowserListener>>>,
    presentation: Mutex<Presentation>,
    sender: mpsc::UnboundedSender<Operation>,
    tasks: RuntimeTasks,
    downloads: crate::school_downloads::SchoolDownloads,
    /// The sites' looks a new view is built with (`create_webview`).
    #[cfg(target_os = "macos")]
    look: Mutex<Vec<String>>,
}
impl NativeBrowser {
    pub(crate) fn new(app: AppHandle) -> Result<Arc<Self>, BrowserError> {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let this = Arc::new(Self {
            app: Mutex::new(Some(app)),
            listener: Mutex::new(None),
            presentation: Mutex::new(Presentation::default()),
            sender,
            tasks: RuntimeTasks::default(),
            downloads: Default::default(),
            #[cfg(target_os = "macos")]
            look: Mutex::new(Vec::new()),
        });
        let weak = Arc::downgrade(&this);
        let tasks = this.tasks.clone();
        let started = this.tasks.spawn(async move {
            loop {
                let operation = tokio::select! {
                    biased;
                    _ = tasks.closed() => break,
                    operation = receiver.recv() => match operation {
                        Some(operation) => operation,
                        None => break,
                    },
                };
                let Some(native) = weak.upgrade() else { break };
                // Platform implementations marshal WebView operations to their UI thread.
                let _ = tokio::task::spawn_blocking(move || native.perform(operation)).await;
            }
        });
        // Without the operation loop every command would be queued and never run.
        if !started {
            return Err(BrowserError::Unavailable(
                "The school view queue could not start.".into(),
            ));
        }
        Ok(this)
    }
    pub(crate) fn listener(&self) -> Option<Arc<dyn SchoolBrowserListener>> {
        self.listener.lock().ok()?.as_ref()?.upgrade()
    }
    pub(crate) fn app(&self) -> Result<AppHandle, BrowserError> {
        self.app
            .lock()
            .map_err(|_| BrowserError::Stopped)?
            .clone()
            .ok_or(BrowserError::Stopped)
    }
    fn send(&self, op: Operation) -> Result<(), BrowserError> {
        if self.tasks.is_closed() {
            return Err(BrowserError::Stopped);
        }
        self.sender.send(op).map_err(|_| BrowserError::Stopped)
    }
    fn perform(self: Arc<Self>, op: Operation) {
        let (id, cause, result) = match op {
            Operation::Present => {
                if let Err(error) = self.apply_visibility() {
                    log::warn!("[school-web] presentation failed: {error}");
                }
                return;
            }
            Operation::Place => {
                if let Err(error) = self.apply_bounds() {
                    log::warn!("[school-web] placement failed: {error}");
                }
                return;
            }
            Operation::Ensure(id, url) => {
                if let Err(error) = self.create(id, url) {
                    log::error!(
                        "[school-web] {} could not be created: {error}",
                        id.site.webview_label()
                    );
                    // Core forgets this generation and creates a new view next time.
                    self.discard(id);
                    if let Some(listener) = self.listener() {
                        listener.closed(id)
                    }
                }
                return;
            }
            Operation::Dispatch(BrowserCommand {
                browser,
                action,
                command: BrowserAction::EvalOtp { page, script },
            }) => {
                let Some(listener) = self.listener() else {
                    return;
                };
                let sent = self.with_view(browser, |view| {
                    let url = view
                        .url()
                        .map_err(|_| "OTP page is unavailable.".to_string())?;
                    if self.current_page(browser) != Some(page)
                        || !view.window().is_visible().unwrap_or(false)
                        || !listener.otp_script_allowed(page, action, &url)
                    {
                        return Err("OTP page changed.".into());
                    }
                    let listener = listener.clone();
                    view.eval_with_callback(script.0, move |raw| {
                        listener.otp_script_result(
                            page,
                            action,
                            serde_json::from_str::<String>(&raw).ok(),
                        );
                    })
                    .map_err(|_| "OTP script could not run.".into())
                });
                if sent.is_err() {
                    listener.otp_script_result(page, action, None);
                }
                return;
            }
            Operation::Dispatch(command) if self.is_popup(command.browser) => {
                let id = command.browser;
                if let Err(error) = self.popup_dispatch(command) {
                    log::warn!("[school-web] popup command not sent: {error}");
                    if let Some(listener) = self.listener() {
                        listener.closed(id);
                    }
                }
                return;
            }
            Operation::Dispatch(command) => {
                let id = command.browser;
                let cause = Some(command.action);
                let result = self.with_view(id, |view| match command.command {
                    BrowserAction::Navigate(url) => view.navigate(url).map_err(|e| e.to_string()),
                    BrowserAction::GoBack => crate::school_web::go(&view, true),
                    BrowserAction::GoForward => crate::school_web::go(&view, false),
                    BrowserAction::Eval(script) => view.eval(&script).map_err(|e| e.to_string()),
                    BrowserAction::EvalOtp { .. } => Err("OTP evaluation requires a page.".into()),
                });
                (id, cause, result)
            }
            Operation::Look(scripts) => {
                // Ahead of the commands queued after it, on the thread the
                // views live on.
                let posted = self.app().map(|app| {
                    #[cfg(target_os = "macos")]
                    let work = move || crate::school_webkit::set_look(scripts);
                    #[cfg(windows)]
                    let work = move || crate::school_webview2::set_look(scripts);
                    app.run_on_main_thread(work)
                });
                if let Ok(Err(error)) = posted {
                    log::warn!("[school-web] looks not sent: {error}");
                }
                return;
            }
            #[cfg(windows)]
            Operation::Store(answer) => {
                let view = self
                    .presentation
                    .lock()
                    .ok()
                    .and_then(|p| p.views.values().next().map(|view| view.native.clone()));
                let _ = answer.send(view);
                return;
            }
            Operation::Dispose(id) if self.is_popup(id) => {
                self.close_popup(id);
                if let Some(listener) = self.listener() {
                    listener.closed(id)
                }
                return;
            }
            Operation::Dispose(id) => {
                self.discard(id);
                if let Some(listener) = self.listener() {
                    listener.closed(id)
                }
                return;
            }
        };
        if let Err(error) = result {
            let Some(listener) = self.listener() else {
                return;
            };
            // A command for a view that no longer exists cannot fail a page of it.
            match self.next_page(id) {
                Some(page) if !matches!(error, BrowserError::Unavailable(_)) => listener
                    .load_failed(LoadFailed {
                        page,
                        cause,
                        url: None,
                        reason: LoadFailure::Other,
                        message: error.to_string(),
                    }),
                _ => listener.closed(id),
            }
        }
    }
    /// Closes a view and every popup over it.
    fn discard(&self, id: BrowserId) {
        let (view, popups) = self
            .presentation
            .lock()
            .ok()
            .map(|mut state| {
                #[cfg(target_os = "macos")]
                if let Some(apart) = state.apart.remove(&id) {
                    state.covered.remove(&id);
                    if let Some(view) = &apart.view {
                        // Off the screen at once, and nothing of the sign-in
                        // stays: wry never releases a closed view.
                        let _ = view.native.hide();
                        let _ = view.native.with_webview(|platform| {
                            // SAFETY: `inner()` is this view's live
                            // WKWebView, on the main thread.
                            unsafe { crate::school_cookies::empty_view(platform.inner()) }
                        });
                    }
                    return (apart.view, Vec::new());
                }
                if !state.views.get(&id.site).is_some_and(|v| v.id == id) {
                    return (None, Vec::new());
                }
                let popups: Vec<_> = state
                    .popups
                    .keys()
                    .filter(|popup| popup.site == id.site)
                    .copied()
                    .collect();
                state.covered.remove(&id);
                (state.views.remove(&id.site), popups)
            })
            .unwrap_or_default();
        for popup in popups {
            self.close_popup(popup);
        }
        if let Some(view) = view {
            #[cfg(target_os = "macos")]
            self.end_file_panels(move |owner| owner == id);
            #[cfg(windows)]
            if let Ok(app) = self.app() {
                let _ = app.run_on_main_thread(move || host::forget(id));
            }
            let _ = view.native.close();
        }
        // The views a sign-in view stood in for show again.
        if let Err(error) = self.apply_visibility() {
            log::warn!("[school-web] presentation failed: {error}");
        }
    }
    /// Ends the file panels of the views and popups `owner` names, each
    /// answering Cancel.
    #[cfg(target_os = "macos")]
    fn end_file_panels(&self, owner: impl Fn(BrowserId) -> bool + Send + 'static) {
        if let Ok(app) = self.app() {
            let _ = app.run_on_main_thread(move || crate::school_webkit::end_file_panels(owner));
        }
    }
    /// Puts the popups back over their views. They are siblings of the
    /// views, so they follow a view's frame and visibility only through
    /// this. Queued behind the bounds and visibility just sent to the views,
    /// so it reads their new state. `focus` gives the keyboard to the page
    /// in front of the view shown (Windows; macOS popups take it themselves).
    pub(crate) fn arrange_popups(&self, focus: bool) {
        let Ok(app) = self.app() else { return };
        #[cfg(target_os = "macos")]
        {
            let _ = focus;
            let _ = app.run_on_main_thread(host::arrange_popups);
        }
        #[cfg(windows)]
        {
            let placement = self.placement(focus);
            let _ = app.run_on_main_thread(move || host::arrange_popups(placement));
        }
    }
    /// Where each site's popups go: over the view's bounds while the person
    /// sees that view, else out of sight.
    #[cfg(windows)]
    pub(crate) fn placement(&self, focus: bool) -> host::Placement {
        let (shown, bounds) = self
            .presentation
            .lock()
            .map(|p| (p.shown().map(|id| id.site), p.bounds))
            .unwrap_or_default();
        host::Placement {
            shown,
            bounds,
            focus,
        }
    }
    /// The view's own page closed it (`window.close()`): Core forgets this
    /// generation and creates a new view next time.
    #[cfg(windows)]
    pub(crate) fn view_closed(&self, id: BrowserId) {
        self.discard(id);
        if let Some(listener) = self.listener() {
            listener.closed(id);
        }
    }
    /// A main view for reaching the school views' cookie store, `None` when
    /// none is open. It answers behind the operations queued before it, so a
    /// view Core asked for just before (`SchoolBrowser::ensure`) is open by
    /// then: Core writes a cold view's cookies right after asking for it.
    #[cfg(windows)]
    pub(crate) fn store_view(
        &self,
    ) -> Result<tokio::sync::oneshot::Receiver<Option<NativeWebview>>, BrowserError> {
        let (answer, view) = tokio::sync::oneshot::channel();
        self.send(Operation::Store(answer))?;
        Ok(view)
    }
    fn is_popup(&self, id: BrowserId) -> bool {
        self.presentation
            .lock()
            .is_ok_and(|p| p.popups.contains_key(&id))
    }
    /// The page counter of a view or popup, read or advanced.
    fn page(&self, id: BrowserId, advance: bool) -> Option<PageId> {
        let step = |page: &AtomicU64| {
            if advance {
                page.fetch_add(1, Ordering::AcqRel) + 1
            } else {
                page.load(Ordering::Acquire)
            }
        };
        let sequence = self
            .presentation
            .lock()
            .ok()
            .and_then(|p| match p.view(id) {
                Some(view) => Some(step(&view.page)),
                None => p.popups.get(&id).map(|popup| step(&popup.page)),
            })?;
        Some(PageId {
            browser: id,
            sequence,
        })
    }
    pub(crate) fn current_page(&self, id: BrowserId) -> Option<PageId> {
        self.page(id, false)
    }
    pub(crate) fn next_page(&self, id: BrowserId) -> Option<PageId> {
        self.page(id, true)
    }
    /// Records a popup Core just registered, before its first report.
    pub(crate) fn popup_opened(&self, id: BrowserId) {
        if let Ok(mut p) = self.presentation.lock() {
            p.popups.insert(
                id,
                PopupRecord {
                    page: AtomicU64::new(0),
                },
            );
        }
    }
    /// A page of a view or popup loaded: its next page.
    pub(crate) fn loaded(&self, id: BrowserId, url: Url) {
        if let (Some(page), Some(listener)) = (self.next_page(id), self.listener()) {
            listener.page_loaded(PageLoaded {
                page,
                cause: None,
                url,
            });
        }
    }
    /// The popup's page or window closed it.
    pub(crate) fn popup_gone(&self, id: BrowserId) {
        let known = self
            .presentation
            .lock()
            .is_ok_and(|mut p| p.popups.remove(&id).is_some());
        if let (true, Some(listener)) = (known, self.listener()) {
            listener.closed(id);
        }
    }
    fn close_popup(&self, id: BrowserId) {
        let record = self
            .presentation
            .lock()
            .ok()
            .and_then(|mut p| p.popups.remove(&id));
        if record.is_none() {
            return;
        }
        if let Ok(app) = self.app() {
            let _ = app.run_on_main_thread(move || {
                host::close_popup(id);
            });
        }
    }
    fn popup_dispatch(&self, command: BrowserCommand) -> Result<(), BrowserError> {
        use host::Command;
        let id = command.browser;
        let action = match command.command {
            BrowserAction::Navigate(url) => Command::Navigate(url),
            BrowserAction::GoBack => Command::GoBack,
            BrowserAction::GoForward => Command::GoForward,
            BrowserAction::Eval(script) => Command::Evaluate(script),
            BrowserAction::EvalOtp { .. } => {
                return Err(BrowserError::Dispatch(
                    "OTP evaluation belongs to the main view.".into(),
                ))
            }
        };
        self.app()?
            .run_on_main_thread(move || {
                host::popup_command(id, action);
            })
            .map_err(|e| BrowserError::Dispatch(e.to_string()))
    }
    fn with_view(
        &self,
        id: BrowserId,
        work: impl FnOnce(NativeWebview) -> Result<(), String>,
    ) -> Result<(), BrowserError> {
        let view = self
            .presentation
            .lock()
            .map_err(|_| BrowserError::Stopped)?
            .view(id)
            .map(|v| v.native.clone())
            .ok_or_else(|| BrowserError::Unavailable("School view is unavailable.".into()))?;
        work(view).map_err(BrowserError::Dispatch)
    }
    fn create(self: &Arc<Self>, id: BrowserId, url: Url) -> Result<(), BrowserError> {
        #[cfg(target_os = "macos")]
        let apart = {
            let p = self
                .presentation
                .lock()
                .map_err(|_| BrowserError::Stopped)?;
            if p.view(id).is_some() {
                return Ok(());
            }
            p.apart.contains_key(&id)
        };
        #[cfg(windows)]
        if self
            .presentation
            .lock()
            .map_err(|_| BrowserError::Stopped)?
            .view(id)
            .is_some()
        {
            return Ok(());
        }
        // A view Core has replaced goes with its popups and file panels:
        // popups are siblings, so closing the view alone would leave them
        // over the new one, taking its clicks and drops.
        let previous = self
            .presentation
            .lock()
            .map_err(|_| BrowserError::Stopped)?
            .views
            .get(&id.site)
            .map(|view| view.id);
        #[cfg(target_os = "macos")]
        let previous = previous.filter(|_| !apart);
        if let Some(previous) = previous {
            self.discard(previous);
        }
        let app = self.app()?;
        let sequence = Arc::new(AtomicU64::new(0));
        let weak = Arc::downgrade(self);
        #[cfg(target_os = "macos")]
        let loaded_sequence = sequence.clone();
        let download_weak = weak.clone();
        let callbacks = ViewCallbacks {
            #[cfg(target_os = "macos")]
            loaded: Arc::new(move |raw| {
                let Ok(url) = Url::parse(raw) else { return };
                let page = PageId {
                    browser: id,
                    sequence: loaded_sequence.fetch_add(1, Ordering::AcqRel) + 1,
                };
                if let Some(listener) = weak.upgrade().and_then(|n| n.listener()) {
                    // WebKit does not expose a request ID here. Never label a late
                    // callback with the most recently dispatched action.
                    listener.page_loaded(PageLoaded {
                        page,
                        cause: None,
                        url,
                    });
                }
            }),
            download: Arc::new(move |event| download(&download_weak, id, event)),
        };
        // WebView2 starts blank and is sent to the page once the host's
        // handlers and settings are in place and the view is registered, so
        // the host finds its page from the first navigation on.
        #[cfg(windows)]
        let start = Url::parse("about:blank").map_err(|e| BrowserError::Dispatch(e.to_string()))?;
        #[cfg(target_os = "macos")]
        let start = url;
        #[cfg(target_os = "macos")]
        let look = self.look.lock().map_err(|_| BrowserError::Stopped)?.clone();
        let view = create_webview(
            &app,
            id,
            start,
            callbacks,
            #[cfg(target_os = "macos")]
            apart,
            #[cfg(target_os = "macos")]
            &look,
        )
        .map_err(BrowserError::Dispatch)?;
        #[cfg(target_os = "macos")]
        let host = self.install_host(id, &view, apart, look);
        #[cfg(windows)]
        if let Err(error) = self.install_host(id, &view) {
            let _ = view.close();
            return Err(error);
        }
        let (visible, bounds) = {
            let mut state = self
                .presentation
                .lock()
                .map_err(|_| BrowserError::Stopped)?;
            let opened = View {
                id,
                native: view.clone(),
                page: sequence,
                #[cfg(target_os = "macos")]
                _host: host,
            };
            #[cfg(target_os = "macos")]
            if apart {
                // Core may have disposed it while it was being built.
                let Some(waiting) = state.apart.get_mut(&id) else {
                    let _ = opened.native.close();
                    return Ok(());
                };
                waiting.view = Some(opened);
                if let Some(zoom) = state.zoom {
                    let _ = view.set_zoom(zoom);
                }
            } else {
                state.views.insert(id.site, opened);
            }
            #[cfg(windows)]
            state.views.insert(id.site, opened);
            (state.shown() == Some(id), state.bounds)
        };
        // A view Core starts blank is blank already, and Core's own first
        // navigation follows: a second blank load would only be cut short by
        // it.
        #[cfg(windows)]
        if url.as_str() != "about:blank" {
            view.navigate(url)
                .map_err(|e| BrowserError::Dispatch(e.to_string()))?;
        }
        log::info!(
            "[school-web] {:?} view {} mounted window={} shown={visible}",
            id.site,
            id.generation,
            view.window().label()
        );
        place_view(&view, visible, bounds).map_err(BrowserError::Dispatch)?;
        Ok(())
    }

    /// Installs the WebKit host on a new main view. Its popups share the host.
    #[cfg(target_os = "macos")]
    fn install_host(
        self: &Arc<Self>,
        id: BrowserId,
        view: &NativeWebview,
        apart: bool,
        built_with: Vec<String>,
    ) -> Option<crate::school_webkit::DelegateHandle> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let host = SiteHost {
            native: Arc::downgrade(self),
            site: id.site,
        };
        let installed = view.with_webview(move |platform| {
            // SAFETY: `inner()` is this view's live WKWebView, and
            // `with_webview` invokes this closure on the main thread.
            let handle = unsafe {
                crate::school_webkit::install(
                    platform.inner(),
                    id,
                    apart,
                    std::rc::Rc::new(host),
                    &built_with,
                )
            };
            let _ = sender.send(handle);
        });
        if let Err(error) = installed {
            log::error!(
                "[school-web] {:?} WebKit host unavailable: {error}",
                id.site
            );
            return None;
        }
        // `create` runs off the main thread, so waiting here cannot block it.
        receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .ok()
            .flatten()
    }

    /// Installs the WebView2 host on a new main view. Its popups share the host.
    #[cfg(windows)]
    fn install_host(
        self: &Arc<Self>,
        id: BrowserId,
        view: &NativeWebview,
    ) -> Result<(), BrowserError> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let host = SiteHost {
            native: Arc::downgrade(self),
        };
        let webview = view.clone();
        view.with_webview(move |platform| {
            let _ = sender.send(host::install(&platform, webview, id, host));
        })
        .map_err(|error| BrowserError::Dispatch(error.to_string()))?;
        // `create` runs off the main thread, so waiting here cannot block it.
        receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| BrowserError::Dispatch("The WebView2 host did not answer.".into()))?
            .map_err(BrowserError::Dispatch)
    }

    /// Moves the view on screen, popups included. One out of sight takes the
    /// bounds as it shows (`place_view`).
    fn apply_bounds(&self) -> Result<(), String> {
        let (view, bounds) = {
            let p = self
                .presentation
                .lock()
                .map_err(|_| "School presentation unavailable.")?;
            let view = p.shown().and_then(|id| p.view(id));
            (view.map(|view| view.native.clone()), p.bounds)
        };
        if let Some(view) = view {
            apply_bounds(&view, bounds)?;
            self.arrange_popups(false);
        }
        Ok(())
    }

    fn apply_visibility(&self) -> Result<(), String> {
        let (views, visible, bounds) = {
            let p = self
                .presentation
                .lock()
                .map_err(|_| "School presentation unavailable.")?;
            let shown = p.shown();
            let views = p.views.values();
            #[cfg(target_os = "macos")]
            let views = views.chain(p.apart.values().filter_map(|apart| apart.view.as_ref()));
            let views = views.map(|view| {
                #[cfg(all(target_os = "macos", feature = "dev-school-drag-diagnostics"))]
                log::info!("[school-web] presentation visible={:?} view={:?} window={} covered={} shown={}",
                    p.visible, view.id, view.native.window().label(), p.covered.contains(&view.id), shown == Some(view.id));
                (view.id, view.native.clone())
            }).collect::<Vec<_>>();
            (views, shown, p.bounds)
        };
        // A file panel answers a page the person can see.
        #[cfg(target_os = "macos")]
        self.end_file_panels(move |owner| Some(owner.site) != visible.map(|id| id.site));
        for (id, view) in views {
            place_view(&view, Some(id) == visible, bounds)?;
        }
        self.arrange_popups(true);
        Ok(())
    }
}
impl SchoolBrowser for NativeBrowser {
    fn attach(&self, listener: Weak<dyn SchoolBrowserListener>) -> Result<(), BrowserError> {
        *self.listener.lock().map_err(|_| BrowserError::Stopped)? = Some(listener);
        Ok(())
    }
    fn present(&self, front: Option<SchoolWebSurface>) -> Result<(), BrowserError> {
        self.presentation
            .lock()
            .map_err(|_| BrowserError::Stopped)?
            .visible = front.map(|front| front.site);
        self.send(Operation::Present)
    }
    fn ensure(&self, id: BrowserId, url: Url) -> Result<(), BrowserError> {
        self.send(Operation::Ensure(id, url))
    }
    /// The sites it stands in for leave the screen first, not once it exists.
    #[cfg(target_os = "macos")]
    fn ensure_apart(
        &self,
        id: BrowserId,
        url: Url,
        over: Vec<SchoolSite>,
    ) -> Result<(), BrowserError> {
        self.presentation
            .lock()
            .map_err(|_| BrowserError::Stopped)?
            .apart
            .insert(id, Apart { over, view: None });
        self.send(Operation::Present)?;
        self.send(Operation::Ensure(id, url))
    }
    #[cfg(target_os = "macos")]
    fn apart_cookies(
        &self,
        id: BrowserId,
    ) -> BrowserFuture<'_, Vec<app_core::school_session::WebCookieRead>> {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let asked = self.with_view(id, |view| {
            view.with_webview(move |platform| {
                // SAFETY: `inner()` is this view's live WKWebView, and
                // `with_webview` invokes this closure on the main thread.
                unsafe { crate::school_cookies::read_view(platform.inner(), sender) }
            })
            .map_err(|error| error.to_string())
        });
        Box::pin(async move {
            asked?;
            receiver
                .await
                .map_err(|_| BrowserError::Dispatch("The sign-in view went away.".into()))?
                .map_err(BrowserError::Dispatch)
        })
    }
    fn dispatch(&self, command: BrowserCommand) -> Result<(), BrowserError> {
        self.send(Operation::Dispatch(command))
    }
    fn dispose(&self, id: BrowserId) -> Result<(), BrowserError> {
        self.send(Operation::Dispose(id))
    }
    fn set_look(&self, scripts: Vec<String>) -> Result<(), BrowserError> {
        #[cfg(target_os = "macos")]
        {
            *self.look.lock().map_err(|_| BrowserError::Stopped)? = scripts.clone();
        }
        self.send(Operation::Look(scripts))
    }
    fn cover(&self, id: BrowserId, covered: bool) -> Result<(), BrowserError> {
        {
            let mut p = self
                .presentation
                .lock()
                .map_err(|_| BrowserError::Stopped)?;
            if covered {
                p.covered.insert(id);
            } else {
                p.covered.remove(&id);
            }
        }
        log::info!(
            "[school-web] {:?} view {} covered={covered}",
            id.site,
            id.generation
        );
        self.send(Operation::Present)
    }
    fn shutdown(&self) -> BrowserFuture<'_, ()> {
        Box::pin(async move {
            self.tasks.close();
            self.tasks.wait().await;
            let (views, popups) = {
                let mut p = self
                    .presentation
                    .lock()
                    .map_err(|_| BrowserError::Stopped)?;
                let views = std::mem::take(&mut p.views).into_values();
                #[cfg(target_os = "macos")]
                let views = views.chain(
                    std::mem::take(&mut p.apart)
                        .into_values()
                        .filter_map(|apart| apart.view),
                );
                (
                    views.map(|view| view.native).collect::<Vec<_>>(),
                    p.popups.keys().copied().collect::<Vec<_>>(),
                )
            };
            for popup in popups {
                self.close_popup(popup);
            }
            #[cfg(target_os = "macos")]
            self.end_file_panels(|_| true);
            tokio::task::spawn_blocking(move || {
                for view in views {
                    let _ = view.close();
                }
            })
            .await
            .map_err(|error| BrowserError::Dispatch(error.to_string()))?;
            self.downloads.shutdown().await;
            if let Ok(mut app) = self.app.lock() {
                app.take();
            }
            if let Ok(mut listener) = self.listener.lock() {
                listener.take();
            }
            Ok(())
        })
    }
}

/// Command-facing presentation adapter. Session and pull state lives in Core.
#[derive(Clone)]
pub(crate) struct SchoolWebController {
    native: Arc<NativeBrowser>,
    pub(crate) engine: Arc<SchoolBrowserEngine>,
}
impl SchoolWebController {
    pub(crate) fn new(native: Arc<NativeBrowser>, engine: Arc<SchoolBrowserEngine>) -> Self {
        Self { native, engine }
    }
    pub(crate) fn configure(
        &self,
        app: &AppHandle,
        policy: SchoolWebPolicy,
    ) -> Result<bool, String> {
        use tauri::Manager;
        self.engine
            .configure_restore(
                policy.restore_across_restarts,
                app.path()
                    .app_data_dir()
                    .map_err(|e| e.to_string())?
                    .join("school-web-restore.json"),
            )
            .map_err(|e| e.to_string())
    }
    pub(crate) fn set_bounds(&self, bounds: WebBounds) -> Result<bool, String> {
        self.native
            .presentation
            .lock()
            .map_err(|_| "School presentation unavailable.")?
            .bounds = bounds.sanitized();
        self.native
            .send(Operation::Place)
            .map_err(|error| error.to_string())?;
        Ok(true)
    }
    pub(crate) fn hide_all(&self) -> Result<bool, String> {
        self.engine.leave_screen().map_err(|e| e.to_string())?;
        self.native.apply_visibility()?;
        Ok(true)
    }
    /// `surface` stops showing its site; Core ignores a surface that no
    /// longer presents it.
    pub(crate) fn leave(&self, surface: &str) -> Result<bool, String> {
        self.engine.leave(surface).map_err(|e| e.to_string())?;
        Ok(true)
    }
    pub(crate) fn open(
        &self,
        site: SchoolSite,
        bounds: Option<WebBounds>,
        surface: &str,
        entry: SchoolWebEntry,
    ) -> Result<SchoolWebResult, crate::CommandError> {
        if let Some(bounds) = bounds {
            self.native
                .presentation
                .lock()
                .map_err(|_| "School presentation unavailable.")?
                .bounds = bounds.sanitized();
        }
        // Coded, so the page shows why in the person's language.
        self.engine.open(site, surface, entry).map_err(crate::coded)
    }
    pub(crate) fn close_popup(&self, site: SchoolSite) -> Result<bool, String> {
        self.engine.close_popup(site).map_err(|e| e.to_string())
    }
    pub(crate) fn set_zoom(&self, site: SchoolSite, scale: f64) -> Result<bool, String> {
        if !scale.is_finite() {
            return Err("School view scale must be finite.".into());
        }
        let scale = scale.clamp(0.5, 2.);
        let views: Vec<_> = {
            #[cfg_attr(windows, allow(unused_mut))]
            let mut p = self
                .native
                .presentation
                .lock()
                .map_err(|_| "School presentation unavailable.")?;
            #[cfg(target_os = "macos")]
            {
                p.zoom = Some(scale);
            }
            let views = p.views.get(&site).into_iter();
            #[cfg(target_os = "macos")]
            let views = views.chain(
                p.apart
                    .values()
                    .filter(|apart| apart.over.contains(&site))
                    .filter_map(|apart| apart.view.as_ref()),
            );
            views.map(|view| view.native.clone()).collect()
        };
        if views.is_empty() {
            return Ok(false);
        }
        for view in views {
            view.set_zoom(scale).map_err(|e| e.to_string())?;
        }
        self.native
            .app()
            .and_then(|app| {
                app.run_on_main_thread(move || host::zoom_popups(site, scale))
                    .map_err(|e| BrowserError::Dispatch(e.to_string()))
            })
            .map_err(|e| e.to_string())?;
        Ok(true)
    }
}

/// A view's download, saved through the shell. On Windows the host also
/// learns of it: the navigation it ends is no failure, and a popup closed
/// meanwhile stays until the file is written.
pub(crate) fn download(
    native: &Weak<NativeBrowser>,
    id: BrowserId,
    event: tauri::webview::DownloadEvent<'_>,
) -> bool {
    let Some(native) = native.upgrade() else {
        return false;
    };
    let Ok(app) = native.app() else {
        return false;
    };
    #[cfg(windows)]
    let (requested, finished) = (
        matches!(event, tauri::webview::DownloadEvent::Requested { .. }),
        matches!(event, tauri::webview::DownloadEvent::Finished { .. }),
    );
    // Only the site Core presents starts a download; one already running
    // finishes wherever its site is.
    if matches!(event, tauri::webview::DownloadEvent::Requested { .. })
        && !native
            .presentation
            .lock()
            .is_ok_and(|p| p.visible == Some(id.site))
    {
        return false;
    }
    let accepted = native.downloads.download(&app, id.site, event);
    #[cfg(windows)]
    if requested && accepted {
        host::download_started(id);
    } else if finished {
        host::download_finished(id);
    }
    accepted
}

/// The shell side of the platform host for one site's view and its popups:
/// what the host reports goes to Core through here. Every call arrives on
/// the main thread.
pub(crate) struct SiteHost {
    native: Weak<NativeBrowser>,
    /// For the WebKit host's own saves and popup downloads.
    #[cfg(target_os = "macos")]
    site: SchoolSite,
}

impl SiteHost {
    /// Whether `view`'s page may raise a dialog: Core's foreground owner.
    pub(crate) fn can_present_ui(&self, view: BrowserId) -> bool {
        self.native
            .upgrade()
            .and_then(|native| native.listener())
            .is_some_and(|listener| listener.can_present_ui(view))
    }

    /// Tells the page a native modal is up; the returned closure says it
    /// went away.
    pub(crate) fn dialog_opened(&self) -> Box<dyn Fn()> {
        use tauri::Emitter;
        let app = self.native.upgrade().and_then(|native| native.app().ok());
        if let Some(app) = &app {
            let _ = app.emit_to("main", "school-native-modal", true);
        }
        Box::new(move || {
            if let Some(app) = &app {
                let _ = app.emit_to("main", "school-native-modal", false);
            }
        })
    }

    pub(crate) fn navigation(&self, view: BrowserId, request: Request) -> NavigationDecision {
        let Some(native) = self.native.upgrade() else {
            return NavigationDecision::Deny(DenyReason::Closed);
        };
        let (Some(page), Some(listener)) = (native.current_page(view), native.listener()) else {
            return NavigationDecision::Deny(DenyReason::Closed);
        };
        listener.decide_navigation(NavigationRequest {
            page,
            url: request.url,
            main_frame: request.main_frame,
            kind: request.kind,
            user_gesture: request.user_gesture,
            elsewhere: request.elsewhere,
        })
    }

    pub(crate) fn new_window(
        &self,
        opener: BrowserId,
        request: Request,
        name: Option<String>,
        features: WindowFeatures,
    ) -> NewWindowDecision {
        let Some(native) = self.native.upgrade() else {
            return NewWindowDecision::Deny(DenyReason::Closed);
        };
        let (Some(page), Some(listener)) = (native.current_page(opener), native.listener()) else {
            return NewWindowDecision::Deny(DenyReason::Closed);
        };
        let decision = listener.new_window(NewWindowRequest {
            opener: page,
            url: request.url,
            kind: request.kind,
            user_gesture: request.user_gesture,
            name,
            features,
        });
        if let NewWindowDecision::Popup(id) = decision {
            native.popup_opened(id);
        }
        decision
    }

    pub(crate) fn loaded(&self, view: BrowserId, url: Url) {
        if let Some(native) = self.native.upgrade() {
            native.loaded(view, url);
        }
    }

    /// Where the view's or popup's own history can go from its page.
    pub(crate) fn history(&self, view: BrowserId, back: bool, forward: bool) {
        if let Some(listener) = self.native.upgrade().and_then(|native| native.listener()) {
            listener.history_changed(view, History { back, forward });
        }
    }

    pub(crate) fn failed(
        &self,
        view: BrowserId,
        url: Option<Url>,
        reason: LoadFailure,
        message: String,
    ) {
        let Some(native) = self.native.upgrade() else {
            return;
        };
        if let (Some(page), Some(listener)) = (native.next_page(view), native.listener()) {
            listener.load_failed(LoadFailed {
                page,
                cause: None,
                url,
                reason,
                message,
            });
        }
    }

    /// The popup's page closed it (`window.close()`).
    pub(crate) fn popup_closed(&self, popup: BrowserId) {
        if let Some(native) = self.native.upgrade() {
            native.popup_gone(popup);
        }
    }

    pub(crate) fn open_external(&self, url: Url) {
        if let Some(app) = self.native.upgrade().and_then(|native| native.app().ok()) {
            let _ = app.opener().open_url(url.as_str(), None::<&str>);
        }
    }

    /// `view`'s navigation became a download, shown in place or saved;
    /// `had_page` when the view had committed a page before.
    pub(crate) fn became_download(&self, view: BrowserId, had_page: bool, shown: bool) {
        let Some(native) = self.native.upgrade() else {
            return;
        };
        if let (Some(page), Some(listener)) = (native.current_page(view), native.listener()) {
            listener.became_download(BecameDownload {
                page,
                had_page,
                disposition: if shown {
                    DownloadDisposition::Shown
                } else {
                    DownloadDisposition::Saved
                },
            });
        }
    }

    pub(crate) fn app(&self) -> Option<AppHandle> {
        self.native.upgrade().and_then(|native| native.app().ok())
    }

    #[cfg(windows)]
    pub(crate) fn native(&self) -> Weak<NativeBrowser> {
        self.native.clone()
    }
}

/// What only the WebKit host reports: the PDF viewer's saves, the sign-in
/// sheet, and popups' downloads, which it writes itself.
#[cfg(target_os = "macos")]
impl SiteHost {
    pub(crate) fn save(&self, data: crate::school_webkit::SavedData) {
        if let Some(native) = self.native.upgrade() {
            if let Ok(app) = native.app() {
                native.downloads.save_viewer_data(&app, self.site, data);
            }
        }
    }

    /// The sign-in sheet's words, in the app's language.
    pub(crate) fn sign_in_text(&self) -> &'static crate::native_text::SignInText {
        crate::native_text::sign_in(self.app().as_ref())
    }

    /// Where a file a popup downloads is written; `None` refuses it.
    pub(crate) fn download_destination(
        &self,
        url: Option<Url>,
        suggested: &str,
    ) -> Option<std::path::PathBuf> {
        let native = self.native.upgrade()?;
        let app = native.app().ok()?;
        native
            .downloads
            .popup_destination(&app, self.site, url.as_ref(), suggested)
    }

    pub(crate) fn download_finished(&self, path: std::path::PathBuf, saved: bool) {
        if let Some(native) = self.native.upgrade() {
            if let Ok(app) = native.app() {
                native
                    .downloads
                    .popup_finished(&app, self.site, path, saved);
            }
        }
    }
}
