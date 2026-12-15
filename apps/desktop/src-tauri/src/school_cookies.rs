//! The school views' cookie store as Core's `WebCookieSeed`: Core writes an
//! account's identity before a web operation opens a school page, reads the
//! school cookies back when a page landed signed in, and clears every school
//! website, both accounts', when an account goes.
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

use app_core::{
    net::BoxFuture,
    school_session::{WebCookie, WebCookieRead, WebCookieSeed},
};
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
impl WebCookieSeed for DesktopWebCookies {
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

    fn read(&self) -> BoxFuture<'_, Result<Vec<WebCookieRead>, String>> {
        Box::pin(async move {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            self.app
                .run_on_main_thread(move || native::read(sender))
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
impl WebCookieSeed for DesktopWebCookies {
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

    fn read(&self) -> BoxFuture<'_, Result<Vec<WebCookieRead>, String>> {
        Box::pin(async move {
            // The store is reached through a view. With none open nothing was
            // read: an empty answer would say every stored cookie is gone.
            let view = self
                .school_view()
                .await?
                .ok_or_else(|| "no school view holds the store".to_string())?;
            let (sender, receiver) = tokio::sync::oneshot::channel();
            view.with_webview(move |platform| native::read(platform, sender))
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

/// The school cookies in the store of one view (`SchoolBrowser::ensure_apart`).
///
/// # Safety
/// `web_view` must be a live `WKWebView` (tauri's `PlatformWebview::inner()`),
/// and this must run on the main thread (inside `Webview::with_webview`).
#[cfg(target_os = "macos")]
pub(crate) unsafe fn read_view(
    web_view: *mut std::ffi::c_void,
    done: tokio::sync::oneshot::Sender<Result<Vec<WebCookieRead>, String>>,
) {
    let store = unsafe { (web_view as *const objc2_web_kit::WKWebView).as_ref() }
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
///
/// # Safety
/// As `read_view`.
#[cfg(target_os = "macos")]
pub(crate) unsafe fn empty_view(web_view: *mut std::ffi::c_void) {
    use objc2_web_kit::{WKWebView, WKWebsiteDataStore};
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    // SAFETY: the caller's live view, on the main thread.
    let Some(view) = (unsafe { (web_view as *const WKWebView).as_ref() }) else {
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
fn store_view(app: &AppHandle) -> Result<Webview, String> {
    let main = app.get_window("main").ok_or("Main window is unavailable")?;
    let blank = Url::parse("about:blank").map_err(|error| error.to_string())?;
    let builder = crate::school_web::school_profile(
        app,
        WebviewBuilder::new(CLEAR_LABEL, WebviewUrl::External(blank)),
    )?;
    let view = main
        .add_child(
            builder,
            LogicalPosition::new(0.0, 0.0),
            LogicalSize::new(1.0, 1.0),
        )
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
mod native {
    use super::{answer, Done, WebCookie, WebCookieRead};
    use crate::school_browser_native::SCHOOL_DATA_STORE;
    use app_core::school_session::is_school_domain;
    use block2::RcBlock;
    use objc2::{rc::Retained, MainThreadMarker};
    use objc2_foundation::{NSArray, NSDictionary, NSHTTPCookie, NSString, NSURL, NSUUID};
    use objc2_web_kit::{WKWebsiteDataRecord, WKWebsiteDataStore};
    use std::{cell::RefCell, ptr::NonNull, rc::Rc};
    use tokio::sync::oneshot::Sender;

    /// The school views' persistent store (`data_store_identifier`).
    fn store(mtm: MainThreadMarker) -> Retained<WKWebsiteDataStore> {
        let identifier = NSUUID::from_bytes(SCHOOL_DATA_STORE);
        // SAFETY: on the main thread (`mtm`), with a non-zero identifier.
        unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&identifier, mtm) }
    }

    /// Parses each value with WebKit's own reader for its URL and hands it
    /// to the store's cookie store; answers once WebKit has called back for
    /// the last one. Runs on the main thread.
    pub(super) fn write(cookies: &[WebCookie], done: Sender<Result<(), String>>) {
        let Some(mtm) = MainThreadMarker::new() else {
            let _ = done.send(Err("the school store is reached on the main thread".into()));
            return;
        };
        let mut parsed = Vec::new();
        for cookie in cookies {
            let Some(url) = NSURL::URLWithString(&NSString::from_str(&cookie.url)) else {
                let _ = done.send(Err("a cookie URL is invalid".into()));
                return;
            };
            let key = NSString::from_str("Set-Cookie");
            let value = NSString::from_str(&cookie.set_cookie);
            let headers = NSDictionary::from_slices(&[&*key], &[&*value]);
            let found = NSHTTPCookie::cookiesWithResponseHeaderFields_forURL(&headers, &url);
            if found.is_empty() {
                let _ = done.send(Err("WebKit could not read a cookie".into()));
                return;
            }
            parsed.extend(found.iter());
        }
        if parsed.is_empty() {
            let _ = done.send(Ok(()));
            return;
        }
        // SAFETY: on the main thread, with the school store's own cookies.
        let cookie_store = unsafe { store(mtm).httpCookieStore() };
        let left = Rc::new(RefCell::new(parsed.len()));
        let done: Done = Rc::new(RefCell::new(Some(done)));
        for cookie in parsed {
            let left = left.clone();
            let done = done.clone();
            let handler = RcBlock::new(move || {
                let mut count = left.borrow_mut();
                *count -= 1;
                if *count == 0 {
                    answer(&done, Ok(()));
                }
            });
            // SAFETY: on the main thread, with the store's own cookie store.
            unsafe { cookie_store.setCookie_completionHandler(&cookie, Some(&handler)) };
        }
    }

    /// Reads the school views' store.
    pub(super) fn read(done: Sender<Result<Vec<WebCookieRead>, String>>) {
        let Some(mtm) = MainThreadMarker::new() else {
            let _ = done.send(Err("the school store is reached on the main thread".into()));
            return;
        };
        read_store(&store(mtm), done);
    }

    /// Answers once WebKit has called back. Runs on the main thread.
    pub(super) fn read_store(
        store: &WKWebsiteDataStore,
        done: Sender<Result<Vec<WebCookieRead>, String>>,
    ) {
        let done: Done<Vec<WebCookieRead>> = Rc::new(RefCell::new(Some(done)));
        let handler = RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
            // SAFETY: WebKit hands a valid array for the call's duration.
            let cookies = unsafe { cookies.as_ref() };
            let read = cookies
                .iter()
                .filter_map(|cookie| {
                    let domain = cookie.domain().to_string();
                    if !is_school_domain(&domain) {
                        return None;
                    }
                    Some(WebCookieRead {
                        name: cookie.name().to_string(),
                        value: cookie.value().to_string(),
                        domain,
                        path: cookie.path().to_string(),
                        secure: cookie.isSecure(),
                        http_only: cookie.isHTTPOnly(),
                        same_site: cookie.sameSitePolicy().map(|policy| policy.to_string()),
                        expires: cookie
                            .expiresDate()
                            .map(|at| at.timeIntervalSince1970() as i64),
                    })
                })
                .collect();
            answer(&done, Ok(read));
        });
        // SAFETY: on the main thread, with the store's own cookies.
        unsafe { store.httpCookieStore().getAllCookies(&handler) };
    }

    /// Removes the website data records (cookies, storage, caches) of every
    /// school domain and answers once WebKit has. Runs on the main thread.
    pub(super) fn clear(done: Sender<Result<(), String>>) {
        let Some(mtm) = MainThreadMarker::new() else {
            let _ = done.send(Err("the school store is reached on the main thread".into()));
            return;
        };
        let store = store(mtm);
        // SAFETY: on the main thread.
        let types = unsafe { WKWebsiteDataStore::allWebsiteDataTypes(mtm) };
        let done: Done = Rc::new(RefCell::new(Some(done)));
        let fetched = {
            let store = store.clone();
            let types = types.clone();
            RcBlock::new(move |records: NonNull<NSArray<WKWebsiteDataRecord>>| {
                // SAFETY: WebKit hands a valid array for the call's duration.
                let records = unsafe { records.as_ref() };
                let chosen: Vec<Retained<WKWebsiteDataRecord>> = records
                    .iter()
                    // SAFETY: a record's display name is its registrable domain.
                    .filter(|record| is_school_domain(&unsafe { record.displayName() }.to_string()))
                    .collect();
                log::info!(
                    "[school-web] clearing {} school website records",
                    chosen.len()
                );
                if chosen.is_empty() {
                    answer(&done, Ok(()));
                    return;
                }
                let chosen = NSArray::from_retained_slice(&chosen);
                let removed = {
                    let done = done.clone();
                    RcBlock::new(move || answer(&done, Ok(())))
                };
                // SAFETY: on the main thread (WebKit calls back there), with
                // records this store fetched.
                unsafe {
                    store.removeDataOfTypes_forDataRecords_completionHandler(
                        &types, &chosen, &removed,
                    )
                };
            })
        };
        // SAFETY: on the main thread.
        unsafe { store.fetchDataRecordsOfTypes_completionHandler(&types, &fetched) };
    }
}

#[cfg(windows)]
mod native {
    use super::{answer, Done, WebCookie, WebCookieRead};
    use std::{cell::RefCell, rc::Rc};
    use tauri::webview::cookie::{Cookie, SameSite};
    use tokio::sync::oneshot::Sender;
    use webview2_com::{
        take_pwstr, ClearBrowsingDataCompletedHandler, GetCookiesCompletedHandler,
        Microsoft::Web::WebView2::Win32::{
            ICoreWebView2Cookie, ICoreWebView2CookieList, ICoreWebView2CookieManager,
            ICoreWebView2Profile2, ICoreWebView2_13, ICoreWebView2_2,
            COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE,
            COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
        },
    };
    use windows::core::{Interface, HSTRING};

    /// Removes all browsing data (cookies, storage, caches) of the school
    /// views' own WebView2 profile, which no other view uses, and answers
    /// once WebView2 has. Runs on the view's thread.
    pub(super) fn clear(
        platform: tauri::webview::PlatformWebview,
        done: Sender<Result<(), String>>,
    ) {
        let done: Done = Rc::new(RefCell::new(Some(done)));
        let handler = {
            let done = done.clone();
            ClearBrowsingDataCompletedHandler::create(Box::new(
                move |result: windows::core::Result<()>| {
                    answer(&done, result.map_err(|error| error.message().to_string()));
                    Ok(())
                },
            ))
        };
        // SAFETY: WebView2 calls on the view's own (UI) thread, where
        // `with_webview` runs this.
        let started = unsafe {
            platform
                .controller()
                .CoreWebView2()
                .and_then(|view| view.cast::<ICoreWebView2_13>())
                .and_then(|view| view.Profile())
                .and_then(|profile| profile.cast::<ICoreWebView2Profile2>())
                .and_then(|profile| profile.ClearBrowsingDataAll(&handler))
        };
        if let Err(error) = started {
            answer(&done, Err(error.message().to_string()));
        }
    }

    /// Answers once WebView2 has called back. Runs on the view's thread.
    pub(super) fn read(
        platform: tauri::webview::PlatformWebview,
        done: Sender<Result<Vec<WebCookieRead>, String>>,
    ) {
        let done: Done<Vec<WebCookieRead>> = Rc::new(RefCell::new(Some(done)));
        let handler = {
            let done = done.clone();
            GetCookiesCompletedHandler::create(Box::new(
                move |result: windows::core::Result<()>, list: Option<ICoreWebView2CookieList>| {
                    let read = result
                        .map_err(|error| error.message().to_string())
                        .and_then(|()| list.map(|list| cookies(&list)).unwrap_or(Ok(Vec::new())));
                    answer(&done, read);
                    Ok(())
                },
            ))
        };
        // SAFETY: WebView2 calls on the view's own (UI) thread, where
        // `with_webview` runs this. An empty URI asks for every cookie.
        let started = unsafe {
            platform
                .controller()
                .CoreWebView2()
                .and_then(|view| view.cast::<ICoreWebView2_2>())
                .and_then(|view| view.CookieManager())
                .and_then(|manager| manager.GetCookies(&HSTRING::new(), &handler))
        };
        if let Err(error) = started {
            answer(&done, Err(error.message().to_string()));
        }
    }

    fn cookies(list: &ICoreWebView2CookieList) -> Result<Vec<WebCookieRead>, String> {
        let error = |error: windows::core::Error| error.message().to_string();
        let mut read = Vec::new();
        // SAFETY: on the view's thread, inside WebView2's completion handler.
        unsafe {
            let mut count = 0_u32;
            list.Count(&mut count).map_err(error)?;
            for index in 0..count {
                let cookie: ICoreWebView2Cookie = list.GetValueAtIndex(index).map_err(error)?;
                let text =
                    |get: &dyn Fn(*mut windows::core::PWSTR) -> windows::core::Result<()>| {
                        let mut value = windows::core::PWSTR::null();
                        get(&mut value).map(|()| take_pwstr(value))
                    };
                let domain = text(&|out| cookie.Domain(out)).map_err(error)?;
                if !app_core::school_session::is_school_domain(&domain) {
                    continue;
                }
                let flag = |get: &dyn Fn(*mut windows::core::BOOL) -> windows::core::Result<()>| {
                    let mut value = windows::core::BOOL::default();
                    get(&mut value).map(|()| value.as_bool())
                };
                let session = flag(&|out| cookie.IsSession(out)).map_err(error)?;
                let secure = flag(&|out| cookie.IsSecure(out)).map_err(error)?;
                let mut kind = COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE;
                cookie.SameSite(&mut kind).map_err(error)?;
                // `SameSite=None` stands only with `Secure`; WebView2 reports
                // the kind as None for a cookie that named none.
                let same_site = match kind {
                    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT => Some("Strict"),
                    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX => Some("Lax"),
                    _ if secure => Some("None"),
                    _ => None,
                };
                let mut expires = 0_f64;
                cookie.Expires(&mut expires).map_err(error)?;
                read.push(WebCookieRead {
                    name: text(&|out| cookie.Name(out)).map_err(error)?,
                    value: text(&|out| cookie.Value(out)).map_err(error)?,
                    domain,
                    path: text(&|out| cookie.Path(out)).map_err(error)?,
                    secure,
                    http_only: flag(&|out| cookie.IsHttpOnly(out)).map_err(error)?,
                    same_site: same_site.map(str::to_owned),
                    expires: (!session).then_some(expires as i64),
                });
            }
        }
        Ok(read)
    }

    /// Writes every cookie into WebView2's cookie manager on the view's
    /// thread and answers once they are in the store. `AddOrUpdateCookie`
    /// has no completion and the network process applies it later, so a
    /// navigation sent at once could go without the cookie. The manager
    /// takes its calls in order, so a `GetCookies` sent after the writes
    /// answers once they are in.
    pub(super) fn write(
        platform: tauri::webview::PlatformWebview,
        cookies: &[WebCookie],
        done: Sender<Result<(), String>>,
    ) {
        let manager = match add(&platform, cookies) {
            Ok(manager) => manager,
            Err(error) => {
                let _ = done.send(Err(error));
                return;
            }
        };
        let done: Done = Rc::new(RefCell::new(Some(done)));
        let handler = {
            let done = done.clone();
            GetCookiesCompletedHandler::create(Box::new(
                move |result: windows::core::Result<()>, _: Option<ICoreWebView2CookieList>| {
                    answer(&done, result.map_err(|error| error.message().to_string()));
                    Ok(())
                },
            ))
        };
        // SAFETY: on the view's thread, on the manager the writes went to.
        // An empty URI asks for every cookie.
        if let Err(error) = unsafe { manager.GetCookies(&HSTRING::new(), &handler) } {
            answer(&done, Err(error.message().to_string()));
        }
    }

    fn add(
        platform: &tauri::webview::PlatformWebview,
        cookies: &[WebCookie],
    ) -> Result<ICoreWebView2CookieManager, String> {
        let error = |error: windows::core::Error| error.message().to_string();
        // SAFETY: WebView2 calls on the view's own (UI) thread, where
        // `with_webview` runs this.
        unsafe {
            let manager = platform
                .controller()
                .CoreWebView2()
                .map_err(error)?
                .cast::<ICoreWebView2_2>()
                .map_err(error)?
                .CookieManager()
                .map_err(error)?;
            for raw in cookies {
                let url = url::Url::parse(&raw.url).map_err(|error| error.to_string())?;
                let cookie =
                    Cookie::parse(raw.set_cookie.clone()).map_err(|error| error.to_string())?;
                // A Domain attribute keeps its leading dot, which WebView2
                // needs to reach the subdomains; without one it is host-only.
                let domain = match cookie.domain() {
                    Some(domain) => format!(".{}", domain.trim_start_matches('.')),
                    None => url.host_str().unwrap_or_default().to_owned(),
                };
                let path = cookie
                    .path()
                    .map(str::to_owned)
                    .unwrap_or_else(|| default_path(&url));
                let native = manager
                    .CreateCookie(
                        &HSTRING::from(cookie.name()),
                        &HSTRING::from(cookie.value()),
                        &HSTRING::from(domain),
                        &HSTRING::from(path),
                    )
                    .map_err(error)?;
                native
                    .SetIsHttpOnly(cookie.http_only().unwrap_or(false))
                    .map_err(error)?;
                native
                    .SetIsSecure(cookie.secure().unwrap_or(false))
                    .map_err(error)?;
                if let Some(same_site) = cookie.same_site() {
                    native
                        .SetSameSite(match same_site {
                            SameSite::Strict => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
                            SameSite::Lax => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
                            SameSite::None => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE,
                        })
                        .map_err(error)?;
                }
                // Core sends a lifetime only as an absolute Expires.
                if let Some(at) = cookie.expires_datetime() {
                    native
                        .SetExpires(at.unix_timestamp() as f64)
                        .map_err(error)?;
                }
                manager.AddOrUpdateCookie(&native).map_err(error)?;
            }
            Ok(manager)
        }
    }

    /// RFC 6265 §5.1.4: the request path up to its last `/`, or `/`.
    fn default_path(url: &url::Url) -> String {
        match url.path().rfind('/') {
            Some(0) | None => "/".into(),
            Some(end) => url.path()[..end].to_owned(),
        }
    }
}
