//! The cookie manager's records and rules: the latest valid school cookies
//! of each account, as the device keeps them.
//!
//! Each account has one identity, shared by Core and the web: whoever last
//! confirmed it valid wins. An identity the web brought that was not matched
//! to the saved account (`fingerprint`) is the web's only, kept beside it.
//! Site sessions are kept per user: Core's site instances (one jar per site)
//! and the web view's (every other school cookie of the account's domains),
//! never mixed.
//!
//! Every record carries its format, where it came from (platform, app
//! version, Core or the web), the account generation it was written in, its
//! state and a CRC32 over all of that and its cookies. A record whose CRC
//! does not match is dropped as corrupt, never read as a session. A record
//! read back after a restart is unconfirmed: only the school's redirects
//! say whether it still holds.
//!
//! Nothing here leaves the device or is counted: the platform metadata says
//! which build wrote a record, for reading it back, and the fingerprint is a
//! keyed hash that only this device's vault key reproduces.

use super::WebCookie;
use crate::school_auth::SchoolAuthProfile;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use url::Url;

/// The format every record of this build writes.
pub(crate) const RECORD_FORMAT: u8 = 1;

/// The platform a record was written on, fixed at build time.
#[cfg(target_os = "macos")]
const PLATFORM: &str = "macos";
#[cfg(target_os = "windows")]
const PLATFORM: &str = "windows";
#[cfg(target_os = "ios")]
const PLATFORM: &str = "ios";
#[cfg(target_os = "android")]
const PLATFORM: &str = "android";
/// A build host running the tests.
#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "ios",
    target_os = "android"
)))]
const PLATFORM: &str = "host";

/// Which side of the app handed the cookies over.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Shell {
    /// Core's own HTTP sign-in, verification or site session.
    #[default]
    Core,
    /// The shell's web view.
    Web,
}

/// Where a record came from.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Origin {
    pub(crate) platform: String,
    pub(crate) app_version: String,
    pub(crate) shell: Shell,
}

impl Origin {
    pub(crate) fn here(shell: Shell) -> Self {
        Self {
            platform: PLATFORM.to_owned(),
            app_version: crate::announcements::app_version().unwrap_or_default(),
            shell,
        }
    }
}

/// How far a record is trusted.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum RecordState {
    /// Read back after a restart, or never confirmed.
    Unconfirmed,
    /// The school accepted it at `at` (Unix seconds).
    Confirmed { at: i64 },
    /// The school sent it to the sign-in page.
    Invalid,
}

impl RecordState {
    /// What a record restored after a restart counts as: a known invalid one
    /// stays invalid, everything else waits for the school.
    pub(crate) fn restored(self) -> Self {
        match self {
            Self::Invalid => Self::Invalid,
            _ => Self::Unconfirmed,
        }
    }

    /// Orders records by how recently they were confirmed; unconfirmed
    /// first, invalid never chosen.
    fn rank(self) -> Option<i64> {
        match self {
            Self::Unconfirmed => Some(i64::MIN),
            Self::Confirmed { at } => Some(at),
            Self::Invalid => None,
        }
    }

    pub(crate) fn confirmed_now() -> Self {
        Self::Confirmed {
            at: crate::clock::now().timestamp(),
        }
    }
}

/// An identity: its cookies and, when it was matched to an account, that
/// account's fingerprint.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct IdentityBody {
    pub(crate) cookies: Vec<WebCookie>,
    pub(crate) account: Option<String>,
}

/// One record, sealed with its CRC.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Record<T> {
    pub(crate) format: u8,
    pub(crate) origin: Origin,
    /// The account generation it was written in.
    pub(crate) account: u64,
    pub(crate) state: RecordState,
    pub(crate) body: T,
    pub(crate) crc: u32,
}

/// What the CRC covers: everything but the CRC itself.
#[derive(Serialize)]
struct Sealed<'a, T> {
    format: u8,
    origin: &'a Origin,
    account: u64,
    state: RecordState,
    body: &'a T,
}

impl<T: Serialize> Record<T> {
    pub(crate) fn new(origin: Origin, account: u64, state: RecordState, body: T) -> Self {
        let mut record = Self {
            format: RECORD_FORMAT,
            origin,
            account,
            state,
            body,
            crc: 0,
        };
        record.crc = record.checksum();
        record
    }

    fn checksum(&self) -> u32 {
        let sealed = Sealed {
            format: self.format,
            origin: &self.origin,
            account: self.account,
            state: self.state,
            body: &self.body,
        };
        // A body that does not serialize gets a CRC no record matches.
        serde_json::to_vec(&sealed)
            .map(|bytes| crc32fast::hash(&bytes))
            .unwrap_or(0)
    }

    /// Whether the record is whole and of this build's format.
    pub(crate) fn intact(&self) -> bool {
        self.format == RECORD_FORMAT && self.crc == self.checksum()
    }

    /// The record in a new state, sealed again.
    pub(crate) fn with_state(&self, state: RecordState) -> Self
    where
        T: Clone,
    {
        Self::new(self.origin.clone(), self.account, state, self.body.clone())
    }

    /// The record as a restart reads it back, stamped with the account
    /// generation it is read in.
    pub(crate) fn restored(&self, account: u64) -> Self
    where
        T: Clone,
    {
        Self::new(
            self.origin.clone(),
            account,
            self.state.restored(),
            self.body.clone(),
        )
    }
}

/// `record` when it is intact; a corrupt one is dropped and logged.
pub(crate) fn intact<T: Serialize>(record: Option<Record<T>>, what: &str) -> Option<Record<T>> {
    let record = record?;
    if record.intact() {
        Some(record)
    } else {
        log::warn!(target: "app_core::school_session", "a saved {what} record is corrupt; dropped");
        None
    }
}

/// Which identity a cold web view gets: the latest confirmed one the school
/// has not found invalid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Chosen {
    /// The shared identity (Core's), of this generation.
    Shared(u64),
    /// The web's own identity.
    Web,
}

/// Picks between the shared identity (its generation and state) and the
/// web's own; `None` when neither may be written. On a tie the shared one
/// wins: Core can verify and renew it.
pub(crate) fn choose(
    shared: Option<(u64, RecordState)>,
    web: Option<RecordState>,
) -> Option<Chosen> {
    let shared = shared.and_then(|(generation, state)| Some((generation, state.rank()?)));
    let web = web.and_then(RecordState::rank);
    match (shared, web) {
        (Some((generation, shared)), Some(web)) if shared >= web => {
            Some(Chosen::Shared(generation))
        }
        (_, Some(_)) => Some(Chosen::Web),
        (Some((generation, _)), None) => Some(Chosen::Shared(generation)),
        (None, None) => None,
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

/// One cookie as a shell read it from its web store. WebKit and WebView2
/// give every attribute; Android's `CookieManager` gives only names and
/// values per URL, so `domain` and the rest are `None` and Core completes
/// them (`complete`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebCookieRead {
    /// The URL it was read for: Android's query URL, or else the cookie's
    /// own domain and path as a URL.
    pub url: String,
    pub name: String,
    pub value: String,
    /// The platform's domain, a leading dot for a domain cookie; `None` when
    /// the platform does not say.
    pub domain: Option<String>,
    pub path: Option<String>,
    pub secure: Option<bool>,
    pub http_only: Option<bool>,
    /// The expiry in Unix seconds; `None` for a session cookie or when the
    /// platform does not say.
    pub expires: Option<i64>,
}

/// The URLs Android reads its school cookies at, each host's root first:
/// a cookie seen at a root is `Path=/`, one seen only deeper has that path.
pub fn cookie_urls() -> Vec<&'static str> {
    vec![
        "https://isct.ex-tic.com/",
        "https://isct.ex-tic.com/auth/",
        "https://lms.s.isct.ac.jp/",
        "https://lms.s.isct.ac.jp/2025/",
        "https://portal.nap.gsic.titech.ac.jp/",
        "https://portal.nap.gsic.titech.ac.jp/GetAccess/",
        "https://rp.nap.gsic.titech.ac.jp/",
        "https://kyomu0.gakumu.titech.ac.jp/",
        "https://kyomu0.gakumu.titech.ac.jp/Titech/",
    ]
}

const HTTP_DATE: &str = "%a, %d %b %Y %H:%M:%S GMT";

fn registrable(host: &str) -> Option<&'static str> {
    crate::school_browser::school_domains()
        .find(|domain| crate::school_browser::domain_under(host, domain))
}

/// The directory of `path` (RFC 6265 §5.1.4), the path a cookie read only
/// there has.
fn directory(path: &str) -> String {
    match path.rfind('/') {
        Some(0) | None => "/".to_owned(),
        Some(end) => path[..end].to_owned(),
    }
}

/// The cookies as `Set-Cookie` lines for their URLs, only the school
/// websites' (`is_school_domain`). A cookie whose platform gave no domain
/// (Android) is completed by the known host rules: one the same value
/// reached on two hosts of a school domain is a domain cookie of it, with
/// its leading dot (`.titech.ac.jp`); any other is host-only. Its path is
/// `/` when a host's root saw it, else the shortest directory that did. All
/// school hosts are HTTPS, so it is `Secure`. What a platform does not say
/// about a lifetime makes a session cookie.
pub(crate) fn complete(reads: Vec<WebCookieRead>) -> Vec<WebCookie> {
    let mut out = Vec::new();
    let mut bare: BTreeMap<(String, String), Vec<Url>> = BTreeMap::new();
    for read in reads {
        let Ok(url) = Url::parse(&read.url) else {
            continue;
        };
        let Some(host) = url.host_str().map(str::to_owned) else {
            continue;
        };
        match read.domain.as_deref() {
            Some(domain) => {
                if !super::is_school_domain(domain) {
                    continue;
                }
                let host_only = !domain.starts_with('.');
                let path = read.path.clone().unwrap_or_else(|| directory(url.path()));
                let at = format!("https://{}{}", domain.trim_start_matches('.'), path);
                out.push(WebCookie {
                    url: at,
                    set_cookie: line(
                        &read.name,
                        &read.value,
                        (!host_only).then_some(domain),
                        &path,
                        read.secure.unwrap_or(true),
                        read.http_only.unwrap_or(false),
                        read.expires,
                    ),
                });
            }
            None => {
                if !super::is_school_domain(&host) {
                    continue;
                }
                bare.entry((read.name, read.value)).or_default().push(url);
            }
        }
    }
    for ((name, value), seen) in bare {
        let hosts: BTreeSet<&str> = seen.iter().filter_map(Url::host_str).collect();
        let shared = (hosts.len() > 1)
            .then(|| {
                let first = registrable(hosts.first()?)?;
                hosts
                    .iter()
                    .all(|host| registrable(host) == Some(first))
                    .then_some(first)
            })
            .flatten();
        let path = seen
            .iter()
            .map(|url| {
                if url.path() == "/" {
                    "/".to_owned()
                } else {
                    url.path().trim_end_matches('/').to_owned()
                }
            })
            .min_by_key(String::len)
            .unwrap_or_else(|| "/".to_owned());
        let (domain, host) = match shared {
            Some(domain) => (Some(format!(".{domain}")), domain.to_owned()),
            None => (
                None,
                hosts
                    .first()
                    .map(|host| (*host).to_owned())
                    .unwrap_or_default(),
            ),
        };
        out.push(WebCookie {
            url: format!("https://{host}{path}"),
            set_cookie: line(&name, &value, domain.as_deref(), &path, true, false, None),
        });
    }
    // One order whatever order the platform listed them in, so two reads of
    // the same store compare equal.
    out.sort_by(|a, b| (&a.url, &a.set_cookie).cmp(&(&b.url, &b.set_cookie)));
    out
}

/// One cookie as the `Set-Cookie` line a browser would have received.
pub(super) fn line(
    name: &str,
    value: &str,
    domain: Option<&str>,
    path: &str,
    secure: bool,
    http_only: bool,
    expires: Option<i64>,
) -> String {
    let mut parts = vec![format!("{name}={value}")];
    if let Some(domain) = domain {
        parts.push(format!("Domain={domain}"));
    }
    parts.push(format!("Path={path}"));
    if secure {
        parts.push("Secure".to_owned());
    }
    if http_only {
        parts.push("HttpOnly".to_owned());
    }
    if let Some(at) = expires.and_then(|at| chrono::DateTime::from_timestamp(at, 0)) {
        parts.push(format!("Expires={}", at.format(HTTP_DATE)));
    }
    parts.join("; ")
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

/// An account name as it is compared: trimmed and in lower case, so the
/// portal's capitals and a page's lower case match.
fn normalize(account: &str) -> String {
    account.trim().to_ascii_lowercase()
}

/// The device-keyed fingerprint of an account name: HMAC-SHA256 under this
/// device's vault key, so the manager keeps no student ID, and the value
/// says nothing off this device.
pub(crate) fn fingerprint(key: &[u8], account: &str) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    let tag = ring::hmac::sign(&key, normalize(account).as_bytes());
    data_encoding::HEXLOWER.encode(tag.as_ref())
}

/// Whether one of the account names a page showed is the saved account's.
pub(crate) fn matches_account(key: &[u8], saved: &str, seen: &[String]) -> bool {
    let saved = fingerprint(key, saved);
    seen.iter().any(|name| fingerprint(key, name) == saved)
}

#[cfg(test)]
#[path = "../tests/school_session__cookies.rs"]
mod tests;
