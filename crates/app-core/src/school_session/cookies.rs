//! The rules for the cookies the web view holds, where Core keeps them
//! across a restart (the `web-cookie-records` feature: WebKit and WebView2
//! keep session cookies in memory only). Which of them are an account's
//! identity and which its site sessions, when two identities are one, and
//! what a read replaces in the saved site session.

use super::WebCookie;
use crate::school_auth::SchoolAuthProfile;
use std::collections::BTreeMap;
use url::Url;

/// One cookie as a shell read it from its web store, with every attribute
/// the platform keeps.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebCookieRead {
    pub name: String,
    pub value: String,
    /// A domain cookie's has a leading dot; without one it is host-only.
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// The `SameSite` value (`None`, `Lax`, `Strict`); `None` when the
    /// platform reports none.
    pub same_site: Option<String>,
    /// The expiry in Unix seconds; `None` for a session cookie.
    pub expires: Option<i64>,
}

impl WebCookieRead {
    /// The cookie as the `Set-Cookie` line a browser would have received.
    pub(crate) fn cookie(&self) -> WebCookie {
        let mut parts = vec![format!("{}={}", self.name, self.value)];
        if self.domain.starts_with('.') {
            parts.push(format!("Domain={}", self.domain));
        }
        parts.push(format!("Path={}", self.path));
        if self.secure {
            parts.push("Secure".to_owned());
        }
        if self.http_only {
            parts.push("HttpOnly".to_owned());
        }
        if let Some(same_site) = &self.same_site {
            parts.push(format!("SameSite={same_site}"));
        }
        if let Some(at) = self
            .expires
            .and_then(|at| chrono::DateTime::from_timestamp(at, 0))
        {
            parts.push(format!("Expires={}", at.format(super::HTTP_DATE)));
        }
        WebCookie {
            url: format!(
                "https://{}{}",
                self.domain.trim_start_matches('.'),
                self.path
            ),
            set_cookie: parts.join("; "),
        }
    }
}

/// A cookie as the identity of a value: its name, domain and path.
type Key = (String, String, String);

fn values(cookies: &[WebCookie]) -> BTreeMap<Key, String> {
    let mut found = BTreeMap::new();
    for cookie in cookies {
        let Ok(url) = Url::parse(&cookie.url) else {
            continue;
        };
        let Ok(parsed) = cookie_store::Cookie::parse(cookie.set_cookie.as_str(), &url) else {
            continue;
        };
        let domain = match &parsed.domain {
            cookie_store::CookieDomain::HostOnly(host) => host.clone(),
            cookie_store::CookieDomain::Suffix(suffix) => format!(".{suffix}"),
            _ => continue,
        };
        found.insert(
            (parsed.name().to_owned(), domain, String::from(&parsed.path)),
            parsed.value().to_owned(),
        );
    }
    found
}

/// Whether `offered` carries the identity `current` holds: every cookie of
/// `current` with the same value. A sign-in elsewhere replaces the session
/// cookie's value; extra cookies the pages set themselves change nothing.
pub(crate) fn same_identity(current: &[WebCookie], offered: &[WebCookie]) -> bool {
    let current = values(current);
    let offered = values(offered);
    !current.is_empty()
        && current
            .iter()
            .all(|(key, value)| offered.get(key) == Some(value))
}

/// The web's site session after a read: `old` with every cookie one of
/// `pages` gets replaced by what `fresh` holds for them (so one the site
/// deleted goes), and the cookies of other pages kept as they were. Pages
/// in the middle of a sign-in are not among `pages`, so nothing of theirs is
/// taken or dropped.
pub(crate) fn merge_site(old: &[WebCookie], fresh: &[WebCookie], pages: &[Url]) -> Vec<WebCookie> {
    let seen = |cookie: &WebCookie| {
        let Ok(url) = Url::parse(&cookie.url) else {
            return false;
        };
        cookie_store::Cookie::parse(cookie.set_cookie.as_str(), &url)
            .is_ok_and(|parsed| pages.iter().any(|page| parsed.matches(page)))
    };
    let mut merged: Vec<WebCookie> = old.iter().filter(|cookie| !seen(cookie)).cloned().collect();
    merged.extend(fresh.iter().filter(|cookie| seen(cookie)).cloned());
    // One order whatever order the platform listed them in, so two reads of
    // the same store compare equal.
    merged.sort_by(|a, b| (&a.url, &a.set_cookie).cmp(&(&b.url, &b.set_cookie)));
    merged
}

/// An account's cookies from the web, split by what they are.
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Split {
    /// What the identity provider's pages would get: the identity.
    pub(crate) identity: Vec<WebCookie>,
    /// Every other cookie of the account's domains: the web's site sessions.
    pub(crate) site: Vec<WebCookie>,
}

/// The identity provider's pages of `profile`, where an identity cookie is
/// sent.
fn identity_pages(profile: SchoolAuthProfile) -> &'static [&'static str] {
    match profile {
        SchoolAuthProfile::Science => &["https://isct.ex-tic.com/auth/session"],
        SchoolAuthProfile::TokyoTech => &[
            "https://portal.nap.gsic.titech.ac.jp/GetAccess/Login",
            "https://rp.nap.gsic.titech.ac.jp/",
        ],
    }
}

fn domains(profile: SchoolAuthProfile) -> &'static [&'static str] {
    match profile {
        SchoolAuthProfile::Science => adpt_isct::urls::SCIENCE_DOMAINS,
        SchoolAuthProfile::TokyoTech => adpt_isct::urls::TOKYO_TECH_DOMAINS,
    }
}

/// `profile`'s cookies out of `cookies`, split into its identity and the
/// web's site sessions.
pub(crate) fn split(profile: SchoolAuthProfile, cookies: &[WebCookie]) -> Split {
    let pages: Vec<Url> = identity_pages(profile)
        .iter()
        .filter_map(|page| Url::parse(page).ok())
        .collect();
    let mut split = Split::default();
    for cookie in cookies {
        let Ok(url) = Url::parse(&cookie.url) else {
            continue;
        };
        let Some(host) = url.host_str() else { continue };
        if !domains(profile)
            .iter()
            .any(|domain| crate::school_browser::domain_under(host, domain))
        {
            continue;
        }
        let Ok(parsed) = cookie_store::Cookie::parse(cookie.set_cookie.as_str(), &url) else {
            continue;
        };
        if pages.iter().any(|page| parsed.matches(page)) {
            split.identity.push(cookie.clone());
        } else {
            split.site.push(cookie.clone());
        }
    }
    split
}

#[cfg(test)]
#[path = "../tests/school_session__cookies.rs"]
mod tests;
