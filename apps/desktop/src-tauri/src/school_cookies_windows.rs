//! The school data store on Windows: WebView2's cookie manager and profile.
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
pub(super) fn clear(platform: tauri::webview::PlatformWebview, done: Sender<Result<(), String>>) {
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
pub(crate) fn read(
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
            let text = |get: &dyn Fn(*mut windows::core::PWSTR) -> windows::core::Result<()>| {
                let mut value = windows::core::PWSTR::null();
                get(&mut value).map(|()| take_pwstr(value))
            };
            let domain = text(&|out| cookie.Domain(out)).map_err(error)?;
            if !app_core::school::is_school_domain(&domain) {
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
