//! One cookie jar with a browser's rules (domain, path, expiry), over
//! `cookie_store`. A sign-in attempt, each site instance and nothing else
//! has one; they never share.

use crate::hosts::Host;
use app_infra::web_view::WebCookie;
use cookie_store::CookieStore;
use std::sync::{Mutex, PoisonError};
use url::Url;

/// The cookies a school response from `url` may store. A cookie without
/// `Domain` is host-only and always kept. A `Domain` must cover the response
/// host and name at least a site (`isct.ac.jp`), never a suffix shared by
/// unrelated sites (`ac.jp`). Anything else, and every cookie from a
/// non-school host, is dropped: a jar must not take cookies a browser would
/// refuse.
pub(super) fn storable(url: &Url, set_cookie: &[String]) -> Vec<String> {
    let Some(host) = Host::of(url)
        .filter(|host| *host != Host::IsctData)
        .map(Host::name)
    else {
        return Vec::new();
    };
    app_infra::http::cookies::storable(host, set_cookie)
}

pub(crate) struct Jar(CookieStore);

impl Default for Jar {
    fn default() -> Self {
        Self(CookieStore::new())
    }
}

impl Jar {
    /// The `Cookie` header a browser would send to `url`.
    pub(crate) fn header(&self, url: &Url) -> Option<String> {
        let pairs: Vec<String> = self
            .0
            .get_request_values(url)
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        (!pairs.is_empty()).then(|| pairs.join("; "))
    }

    /// Takes the `Set-Cookie` values of a response from `url`, only those a
    /// school response may set (`storable`).
    pub(crate) fn store(&mut self, url: &Url, set_cookie: &[String]) {
        for line in storable(url, set_cookie) {
            // A value the store refuses (a foreign domain, a bad path) is
            // what a browser would drop as well.
            let _ = self.0.parse(&line, url);
        }
    }

    /// Puts a cookie of an identity back. It was filtered where it came from
    /// (`Walk`, or the browser a person signed in with), and a domain
    /// cookie's URL may name its domain, which is no school host.
    pub(crate) fn restore(&mut self, cookie: &WebCookie) {
        if let Ok(url) = Url::parse(&cookie.url) {
            let _ = self.0.parse(&cookie.set_cookie, &url);
        }
    }

    /// Every cookie, session cookies included: a school session is mostly
    /// session cookies, which `cookie_store`'s plain `save` leaves out.
    pub(crate) fn save(&self) -> Option<String> {
        let mut out = Vec::new();
        cookie_store::serde::json::save_incl_expired_and_nonpersistent(&self.0, &mut out).ok()?;
        String::from_utf8(out).ok()
    }

    /// A saved jar, without what expired since it was saved.
    pub(crate) fn load(saved: &str) -> Option<Self> {
        cookie_store::serde::json::load(saved.as_bytes())
            .ok()
            .map(Self)
    }
}

/// Where a walk through the school's pages reads and writes its cookies.
pub(crate) trait Cookies: Send + Sync {
    fn header(&self, url: &Url) -> Option<String>;
    fn store(&self, url: &Url, set_cookie: &[String]);
}

impl Cookies for Mutex<Jar> {
    fn header(&self, url: &Url) -> Option<String> {
        self.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .header(url)
    }

    fn store(&self, url: &Url, set_cookie: &[String]) {
        self.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .store(url, set_cookie);
    }
}
