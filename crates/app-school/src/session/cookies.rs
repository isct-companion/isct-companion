//! The rules for the cookies a web view holds: which of them are an
//! account's identity, and when two identities are one. Core reads them from
//! the store a person signed in by hand in.

use super::WebCookie;
use crate::session::auth::SchoolAuthProfile;
use app_infra::web_view::WebCookieRead;
use std::collections::BTreeMap;
use url::Url;

/// The cookie a line of Android's `CookieManagerCompat.getCookieInfo`
/// names. It is written as a `Set-Cookie` value, except that a host-only
/// cookie has a `domain` too, without the leading dot of a domain
/// cookie's, which a `Set-Cookie` parser would not tell apart.
#[cfg(any(test, not(feature = "volatile-web-sessions")))]
pub fn read_cookie_info(line: &str) -> Option<WebCookieRead> {
    let parsed = cookie_store::RawCookie::parse(line).ok()?;
    let domain = line.split(';').skip(1).find_map(|attribute| {
        let (name, value) = attribute.split_once('=')?;
        let named = name.trim().eq_ignore_ascii_case("domain");
        named.then(|| value.trim().to_owned())
    })?;
    Some(WebCookieRead {
        name: parsed.name().to_owned(),
        value: parsed.value().to_owned(),
        domain,
        path: parsed.path().unwrap_or("/").to_owned(),
        secure: parsed.secure().unwrap_or(false),
        http_only: parsed.http_only().unwrap_or(false),
        same_site: parsed.same_site().map(|policy| policy.to_string()),
        expires: parsed
            .expires_datetime()
            .map(|expires| expires.unix_timestamp()),
    })
}

/// `read` as the `Set-Cookie` line a browser would have received.
pub(super) fn written(read: &WebCookieRead) -> WebCookie {
    let mut parts = vec![format!("{}={}", read.name, read.value)];
    if read.domain.starts_with('.') {
        parts.push(format!("Domain={}", read.domain));
    }
    parts.push(format!("Path={}", read.path));
    if read.secure {
        parts.push("Secure".to_owned());
    }
    if read.http_only {
        parts.push("HttpOnly".to_owned());
    }
    if let Some(same_site) = &read.same_site {
        parts.push(format!("SameSite={same_site}"));
    }
    if let Some(at) = read
        .expires
        .and_then(|at| chrono::DateTime::from_timestamp(at, 0))
    {
        parts.push(format!("Expires={}", at.format(super::HTTP_DATE)));
    }
    WebCookie {
        url: format!(
            "https://{}{}",
            read.domain.trim_start_matches('.'),
            read.path
        ),
        set_cookie: parts.join("; "),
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

/// The identity provider's pages, whose cookies are the account's identity.
pub(crate) fn identity_pages(profile: SchoolAuthProfile) -> &'static [&'static str] {
    match profile {
        SchoolAuthProfile::Science => &["https://isct.ex-tic.com/auth/session"],
        SchoolAuthProfile::TokyoTech => &[
            "https://portal.nap.gsic.titech.ac.jp/GetAccess/Login",
            "https://rp.nap.gsic.titech.ac.jp/",
        ],
    }
}

/// The identity among `cookies`: what the identity provider's pages would get.
pub(crate) fn identity(profile: SchoolAuthProfile, cookies: &[WebCookie]) -> Vec<WebCookie> {
    let pages: Vec<Url> = identity_pages(profile)
        .iter()
        .filter_map(|page| Url::parse(page).ok())
        .collect();
    cookies
        .iter()
        .filter(|cookie| {
            let Ok(url) = Url::parse(&cookie.url) else {
                return false;
            };
            cookie_store::Cookie::parse(cookie.set_cookie.as_str(), &url)
                .is_ok_and(|parsed| pages.iter().any(|page| parsed.matches(page)))
        })
        .cloned()
        .collect()
}
