//! The school data store on macOS: WebKit's cookie store and website data
//! records.
use super::{answer, Done, WebCookie, WebCookieRead};
use crate::school_webkit::school_store;
use app_core::school::is_school_domain;
use block2::RcBlock;
use objc2::{rc::Retained, MainThreadMarker};
use objc2_foundation::{NSArray, NSDictionary, NSHTTPCookie, NSString, NSURL};
use objc2_web_kit::{WKWebsiteDataRecord, WKWebsiteDataStore};
use std::{cell::RefCell, ptr::NonNull, rc::Rc};
use tokio::sync::oneshot::Sender;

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
    let cookie_store = unsafe { school_store(mtm).httpCookieStore() };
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
    let store = school_store(mtm);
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
            log::info!("[school-web] clearing {} school website records", chosen.len());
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
                store.removeDataOfTypes_forDataRecords_completionHandler(&types, &chosen, &removed)
            };
        })
    };
    // SAFETY: on the main thread.
    unsafe { store.fetchDataRecordsOfTypes_completionHandler(&types, &fetched) };
}
