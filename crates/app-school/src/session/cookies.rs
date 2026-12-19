//! The cookies that are an account's identity: what a sign-in captured, which
//! of the cookies a web view holds are it, and when two identities are one.
//! Core reads a web view's from the store a person signed in by hand in.

use super::jar::Jar;
use crate::session::auth::SchoolAuthProfile;
#[cfg(any(test, not(feature = "volatile-web-sessions")))]
use app_infra::web_view::WebCookieRead;
use app_infra::web_view::{WebCookie, HTTP_DATE};
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, HashSet};
use url::Url;

/// The identity cookies of one sign-in, as the providers sent them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) cookies: Vec<WebCookie>,
}

impl Snapshot {
    /// The last value of each cookie the identity hosts set, in the order
    /// they set them, leaving out the deleted ones. A lifetime becomes an
    /// absolute `Expires`, so writing it later never extends it.
    pub(crate) fn from_responses(lines: Vec<WebCookie>, now: DateTime<Utc>) -> Self {
        let mut seen = HashSet::new();
        let mut kept = Vec::new();
        for cookie in lines.into_iter().rev() {
            let Ok(url) = Url::parse(&cookie.url) else {
                continue;
            };
            let Ok(parsed) = cookie_store::Cookie::parse(cookie.set_cookie.as_str(), &url) else {
                continue;
            };
            let key = (
                parsed.name().to_owned(),
                format!("{:?}", parsed.domain),
                String::from(&parsed.path),
            );
            if !seen.insert(key) || parsed.is_expired() || parsed.value().is_empty() {
                continue;
            }
            kept.push(WebCookie {
                set_cookie: absolute_expiry(&cookie.set_cookie, now),
                url: cookie.url,
            });
        }
        kept.reverse();
        Self { cookies: kept }
    }

    /// A new jar holding exactly these cookies.
    pub(crate) fn jar(&self) -> Jar {
        let mut jar = Jar::default();
        for cookie in &self.cookies {
            jar.restore(cookie);
        }
        jar
    }
}

/// `line` with `Max-Age` or `Expires` replaced by one absolute `Expires`.
fn absolute_expiry(line: &str, now: DateTime<Utc>) -> String {
    let mut attributes = line.split(';');
    let mut kept = vec![attributes.next().unwrap_or("").trim().to_owned()];
    let (mut max_age, mut expires) = (None, None);
    for attribute in attributes {
        let (name, value) = attribute
            .split_once('=')
            .map(|(name, value)| (name.trim(), value.trim()))
            .unwrap_or((attribute.trim(), ""));
        match name.to_ascii_lowercase().as_str() {
            "max-age" => max_age = value.parse::<i64>().ok(),
            "expires" => expires = Some(value.to_owned()),
            "" => {}
            _ => kept.push(attribute.trim().to_owned()),
        }
    }
    let until = match (max_age, expires) {
        (Some(seconds), _) => Some(
            (now + chrono::Duration::seconds(seconds))
                .format(HTTP_DATE)
                .to_string(),
        ),
        (None, expires) => expires,
    };
    if let Some(until) = until {
        kept.push(format!("Expires={until}"));
    }
    kept.join("; ")
}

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
