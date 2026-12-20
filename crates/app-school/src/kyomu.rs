//! 教務Web over Rust HTTP, on an attempt of its site session
//! (`session::Attempt`).
//!
//! These are operations: each GETs one of the six server-rendered student
//! pages with the attempt's cookies, and parses the HTML in
//! `pages::kyomu`. Which address of a page an account has is its student
//! menu's answer, read once per site instance. A session found gone is
//! `NetError::SignInRequired`; recovering it is `session::run`'s.

use crate::hosts::{Host, NetError, NetRequest};
use crate::pages::{
    kyomu::{extract_page, is_login_page, parse_payload, KyomuStage, Menu},
    maintenance_notice,
};
use crate::session::Attempt;
use app_infra::http::{Body, Limits};
use app_rules::school::kyomu::{KyomuPayload, HOST, STUDENT_TOP};
use reqwest::header::REFERER;
use reqwest::Method;
use std::sync::Arc;
use url::Url;

const GETACCESS_HOST: &str = "portal.nap.gsic.titech.ac.jp";
/// The menu every student page is opened from in the browser. Sent as the
/// Referer only; the page itself is never requested.
const MENU: &str = "https://kyomu0.gakumu.titech.ac.jp/Titech/Default.aspx";
/// How the school answered a request, from its status and `Location` alone.
#[derive(Debug, Eq, PartialEq)]
pub enum Reply {
    Page,
    /// Redirected to GetAccess: the 教務 session is gone.
    SessionExpired,
    Unexpected(u16),
}

pub fn classify(status: u16, location: Option<&str>) -> Reply {
    match status {
        200 => Reply::Page,
        300..=399
            if location
                .and_then(target)
                .is_some_and(|url| session_gone(&url)) =>
        {
            Reply::SessionExpired
        }
        status => Reply::Unexpected(status),
    }
}

/// Whether `html`, the page `url` answered with, is 教務Web's sign-in served
/// with a 200 instead of a redirect.
pub fn shows_sign_in(url: &Url, html: &str) -> bool {
    is_login_page(url, html)
}

/// Where a redirect points, resolved against 教務Web (a relative `Location`
/// stays on it).
fn target(location: &str) -> Option<Url> {
    Url::parse(MENU).ok()?.join(location.trim()).ok()
}

/// A session is gone when 教務Web sends the page to GetAccess
/// (`/GetAccess/ResourceList`, observed live: the SSO session expired) or
/// back to its own entry, `Default.aspx` (its own site session expired while
/// GetAccess's lives on). Either way the site's SSO, which enters through
/// `Default.aspx`, builds a new one; a run recovers once, so a page that
/// keeps answering this way still ends the call. Other redirects, GetAccess's
/// menu included, are not a session signal.
fn session_gone(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    match url.host_str() {
        Some(GETACCESS_HOST) => path.starts_with("/getaccess/"),
        Some(HOST) => path == "/titech/default.aspx",
        _ => false,
    }
}

/// A redirect's target without its query, for the log: enough to tell
/// where 教務Web sent a page, never a token it carried.
fn redirect_target(location: Option<&str>) -> String {
    location.and_then(target).map_or_else(
        || "nowhere".into(),
        |url| format!("{}{}", url.host_str().unwrap_or_default(), url.path()),
    )
}

fn invalid(error: impl std::fmt::Display) -> NetError {
    NetError::Invalid(error.to_string())
}

/// The student menu of the 教務Web site instance it was read with: the
/// instance id and the menu. A rebuilt session reads it again; clones
/// share it.
#[derive(Clone, Default)]
pub struct MenuCache(Arc<tokio::sync::Mutex<Option<ReadMenu>>>);

/// A student menu and the site instance it was read with.
type ReadMenu = (u64, Arc<Menu>);

/// This instance's student menu: the cached one, or the student top's,
/// read now.
async fn menu(attempt: &Attempt, cache: &MenuCache) -> Result<Arc<Menu>, NetError> {
    let instance = attempt.instance().await?;
    // Held across the read: 教務Web runs one operation per instance anyway.
    let mut slot = cache.0.lock().await;
    if let Some((id, menu)) = slot.as_ref() {
        if *id == instance {
            return Ok(menu.clone());
        }
    }
    let url = Url::parse(STUDENT_TOP).map_err(invalid)?;
    let html = send(attempt, Method::GET, &url, MENU, Body::None, Limits::page()).await?;
    let menu = Arc::new(Menu::read(url.as_str(), &html).map_err(invalid)?);
    *slot = Some((instance, menu.clone()));
    Ok(menu)
}

/// One of the six pages in `app_rules::school::kyomu::PAGES`, at the address
/// the account's student menu links.
///
/// The payload `parse_payload` accepted: status `"ok"` (persist with
/// `apply_kyomu_payload`) or `"unavailable"`, the school saying in words that
/// the page is not offered to this account (record with
/// `record_kyomu_unavailable`). An incomplete or unfamiliar page is
/// `NetError::Invalid` with the reader's reason; a maintenance page pauses
/// the host (`NetError::HostPaused`).
pub async fn page(
    attempt: &Attempt,
    cache: &MenuCache,
    kind: &str,
) -> Result<KyomuPayload, NetError> {
    let address = menu(attempt, cache).await?.url(kind).map_err(invalid)?;
    let url = Url::parse(&address).map_err(invalid)?;
    let html = send(attempt, Method::GET, &url, MENU, Body::None, Limits::page()).await?;
    let payload = extract_page(url.as_str(), &html);
    // The same trust boundary every 教務 payload has always passed:
    // source identity, completeness, size and record caps.
    let raw = serde_json::to_string(&payload).map_err(invalid)?;
    match parse_payload(&raw).map_err(invalid)? {
        (KyomuStage::Ready | KyomuStage::Unavailable, Some(payload)) => Ok(payload),
        _ => Err(NetError::Invalid("kyomu extraction was incomplete".into())),
    }
}

/// One request with the site instance's cookies; never follows redirects.
/// The one place a 教務 answer is classified (`approach/kyomu-maintenance-handling`): the page, or the
/// session gone (a redirect to the sign-in, or a sign-in form served with
/// 200), the site in maintenance (the host pauses), or an unexpected
/// redirect or status. Every 教務 read starts from what this returns.
async fn send(
    attempt: &Attempt,
    method: Method,
    url: &Url,
    referer: &str,
    body: Body,
    limits: Limits,
) -> Result<String, NetError> {
    let response = attempt
        .send(NetRequest {
            host: Host::Kyomu.name(),
            method,
            url: url.clone(),
            headers: vec![(REFERER, referer.into())],
            body,
            limits,
        })
        .await?;
    let html = match classify(response.status, response.location().as_deref()) {
        Reply::Page => response.text()?,
        Reply::SessionExpired => return Err(NetError::SignInRequired),
        Reply::Unexpected(status) if (300..400).contains(&status) => {
            log::warn!(
                target: "app_school::kyomu",
                "教務Web answered {status} to {} with a redirect to {}",
                url.path(),
                redirect_target(response.location().as_deref())
            );
            return Err(NetError::Http(status));
        }
        // A maintenance page may come with an error status.
        Reply::Unexpected(status) => match response.text() {
            Ok(html) if maintenance_notice(url, &html).is_some() => html,
            _ => return Err(NetError::Http(status)),
        },
    };
    if let Some(notice) = maintenance_notice(url, &html) {
        return Err(attempt.maintenance(Some(notice)));
    }
    if shows_sign_in(url, &html) {
        return Err(NetError::SignInRequired);
    }
    Ok(html)
}

#[cfg(test)]
#[path = "tests/school__kyomu.rs"]
mod tests;
