//! The school views' cookie store as Core's `SharedStore`: Core writes an
//! account's identity before a web operation opens a school page, and clears
//! every school website, both accounts', when an account goes. Only the store
//! of a sign-in by hand is read (`read_view`).
//! Nothing here decides: Core's queue runs the calls one at a time, drops
//! stale writes and bounds the wait. A call answers once the platform
//! confirmed it, however long that takes.
//!
//! Every write goes through the platform's own `Set-Cookie` handling, never
//! Tauri's `Webview::set_cookie`: that builds the cookie from the `cookie`
//! crate, whose `domain()` drops a Domain attribute's leading dot, and a
//! dotless domain is host-only to WebKit, so `AUTH_SESSION_ID` for
//! `.titech.ac.jp` never reached 教務Web.
//!
//! - macOS: the school data store itself (`SCHOOL_DATA_STORE`), no view
//!   needed. `NSHTTPCookie cookiesWithResponseHeaderFields:forURL:` (WebKit's
//!   parser keeps the dot, the path, HttpOnly, Secure and SameSite) into its
//!   `WKHTTPCookieStore`, each write awaited through its completion handler;
//!   a read is `getAllCookies`, with every attribute WebKit keeps; a clear
//!   removes the website data records (cookies, storage, caches) of every
//!   school domain.
//! - Windows: WebView2's `CookieManager`, reached through a school view,
//!   which the school views' queue hands over behind the views Core asked
//!   for before (`NativeBrowser::store_view`): Core writes a cold view's
//!   cookies right after asking for the view, before WebView2 has built it.
//!   A write is `AddOrUpdateCookie` with the leading dot of a Domain
//!   attribute put back. It has no completion and the network process
//!   applies it later, so the next navigation could go without the cookie
//!   and land on the sign-in page; a `GetCookies` behind the writes, on the
//!   same cookie manager, answers once they are in the store. The school
//!   views have a WebView2 data directory of their own
//!   (`school_web::school_profile`), so a clear removes all of that
//!   profile's browsing data (`ClearBrowsingDataAll`), awaited through its
//!   completion handler. A read is `GetCookies` for every URL, through its
//!   completion handler.

use app_core::ports::{BoxFuture, SharedStore, WebCookie, WebCookieRead};
#[cfg(windows)]
use std::sync::Arc;
use tauri::AppHandle;
#[cfg(windows)]
use tauri::{
    webview::WebviewBuilder, LogicalPosition, LogicalSize, Manager, Url, Webview, WebviewUrl,
};

/// A view in the school store, made only when a clear finds no school view
/// in this process: cookies are reached through a view.
#[cfg(windows)]
const CLEAR_LABEL: &str = "school-cookie-clear";

pub(crate) struct DesktopWebCookies {
    app: AppHandle,
    /// The school views, which share the school store
    /// (`school_web::school_profile`).
    #[cfg(windows)]
    views: Arc<crate::school_browser_native::NativeBrowser>,
}

impl DesktopWebCookies {
    pub(crate) fn new(
        app: AppHandle,
        #[cfg(windows)] views: Arc<crate::school_browser_native::NativeBrowser>,
    ) -> Self {
        Self {
            app,
            #[cfg(windows)]
            views,
        }
    }

    /// A school view, once every view Core asked for before this call is
    /// open; `None` when none is.
    #[cfg(windows)]
    async fn school_view(&self) -> Result<Option<Webview>, String> {
        let view = self.views.store_view().map_err(|error| error.to_string())?;
        view.await
            .map_err(|_| "the school views went away".to_string())
    }
}

#[cfg(target_os = "macos")]
impl SharedStore for DesktopWebCookies {
    fn write(&self, cookies: Vec<WebCookie>) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            self.app
                .run_on_main_thread(move || native::write(&cookies, sender))
                .map_err(|error| error.to_string())?;
            receiver
                .await
                .map_err(|_| "the school store went away".to_string())?
        })
    }

    fn clear(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            self.app
                .run_on_main_thread(move || native::clear(sender))
                .map_err(|error| error.to_string())?;
            receiver
                .await
                .map_err(|_| "the school store went away".to_string())?
        })
    }
}

#[cfg(windows)]
impl SharedStore for DesktopWebCookies {
    fn write(&self, cookies: Vec<WebCookie>) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            // Core asks for the site's view before it writes, so a school
            // view exists whenever a write is due.
            let view = self
                .school_view()
                .await?
                .ok_or_else(|| "no school view holds the store".to_string())?;
            let (sender, receiver) = tokio::sync::oneshot::channel();
            view.with_webview(move |platform| native::write(platform, &cookies, sender))
                .map_err(|error| error.to_string())?;
            receiver
                .await
                .map_err(|_| "the school view went away".to_string())?
        })
    }

    fn clear(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            // The store is reached through a view: a temporary one when no
            // school view exists.
            let (view, temporary) = match self.school_view().await? {
                Some(view) => (view, false),
                None => (store_view(&self.app)?, true),
            };
            let (sender, receiver) = tokio::sync::oneshot::channel();
            let result = match view.with_webview(move |platform| native::clear(platform, sender)) {
                Ok(()) => receiver
                    .await
                    .map_err(|_| "the school view went away".to_string())
                    .and_then(|answer| answer),
                Err(error) => Err(error.to_string()),
            };
            if temporary {
                let _ = view.close();
            }
            result
        })
    }
}

/// The school cookies in the store of one view (`Browser::ensure_isolated`).
#[cfg(target_os = "macos")]
pub(crate) fn read_view(
    platform: tauri::webview::PlatformWebview,
    done: tokio::sync::oneshot::Sender<Result<Vec<WebCookieRead>, String>>,
) {
    // SAFETY: `inner()` is the live WKWebView of the view whose
    // `with_webview` runs this, on the main thread.
    let store = unsafe { (platform.inner() as *const objc2_web_kit::WKWebView).as_ref() }
        .map(|view| unsafe { view.configuration().websiteDataStore() });
    match store {
        Some(store) => native::read_store(&store, done),
        None => {
            let _ = done.send(Err("the sign-in view went away".into()));
        }
    }
}

/// Leaves nothing in a view about to close that has a store of its own: its
/// page stops, and the store's cookies, storage and caches go.
#[cfg(target_os = "macos")]
pub(crate) fn empty_view(platform: tauri::webview::PlatformWebview) {
    use objc2_web_kit::{WKWebView, WKWebsiteDataStore};
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    // SAFETY: as in `read_view`.
    let Some(view) = (unsafe { (platform.inner() as *const WKWebView).as_ref() }) else {
        return;
    };
    unsafe {
        view.stopLoading();
        view.loadHTMLString_baseURL(objc2_foundation::ns_string!(""), None);
        view.configuration()
            .websiteDataStore()
            .removeDataOfTypes_modifiedSince_completionHandler(
                &WKWebsiteDataStore::allWebsiteDataTypes(mtm),
                &objc2_foundation::NSDate::distantPast(),
                &block2::RcBlock::new(|| {}),
            );
    }
}

#[cfg(windows)]
pub(crate) use native::read as read_view;

#[cfg(windows)]
fn store_view(app: &AppHandle) -> Result<Webview, String> {
    let main = app.get_window("main").ok_or("Main window is unavailable")?;
    let blank = Url::parse("about:blank").map_err(|error| error.to_string())?;
    let builder = crate::school_web::school_profile(
        app,
        WebviewBuilder::new(CLEAR_LABEL, WebviewUrl::External(blank)),
        None,
    )?;
    let view = main
        .add_child(builder, LogicalPosition::new(0.0, 0.0), LogicalSize::new(1.0, 1.0))
        .map_err(|error| format!("School data store is unavailable: {error}"))?;
    view.hide().map_err(|error| error.to_string())?;
    Ok(view)
}

#[cfg(any(target_os = "macos", windows))]
use std::{cell::RefCell, rc::Rc};
#[cfg(any(target_os = "macos", windows))]
use tokio::sync::oneshot::Sender;

#[cfg(any(target_os = "macos", windows))]
type Done<T = ()> = Rc<RefCell<Option<Sender<Result<T, String>>>>>;

#[cfg(any(target_os = "macos", windows))]
fn answer<T>(done: &Done<T>, result: Result<T, String>) {
    if let Some(done) = done.borrow_mut().take() {
        let _ = done.send(result);
    }
}

#[cfg(target_os = "macos")]
#[path = "school_cookies_macos.rs"]
mod native;
#[cfg(windows)]
#[path = "school_cookies_windows.rs"]
mod native;
