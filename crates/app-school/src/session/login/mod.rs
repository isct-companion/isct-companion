//! An account sign-in over HTTP, with no web view: Extic (Science Tokyo ID,
//! password, App one-time password) and GetAccess (Tokyo Tech account,
//! password, then the Matrix challenge).
//!
//! Only the identity provider's own sign-in page gets the password and the
//! second factor, and only at its own form address. The flow never trusts a
//! provider's "carry on" answer: it ends by opening the target (the LMS
//! dashboard, GetAccess's resource list with its portal menu: `approach/getaccess-cert-page-redirect`), and
//! only that page proves the sign-in. A page
//! asking again for a factor already sent ends the flow instead of sending
//! it twice: a wrong password, Matrix answer or one-time password must never
//! be retried until the account locks (Extic then answers 401 to the right
//! password too). A maintenance page of the target ends it with no verdict.
//!
//! The attempt's jar is thrown away afterwards. What it keeps is the
//! identity snapshot: every `Set-Cookie` the identity hosts sent, with the
//! URL it came from, the last value of each cookie.

mod otp;
mod science;
mod tokyo;

pub(crate) use otp::fresh_otp;
pub(super) use science::science;
pub(super) use tokyo::tokyo;

use super::{
    walk::{is_lms_acs, Page, Walk, WalkError},
    Snapshot,
};
use crate::{
    hosts::NetError,
    pages::{login::Form, maintenance_notice},
    session::{auth::SchoolAuthProfile, SchoolSignInProblemKind as Kind},
};
use app_infra::web_view::WebCookie;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use url::Url;

/// The LMS dashboard: opening it starts the SAML hand-off that ends in a
/// Moodle session, and it is the page that proves an LMS session.
pub(crate) const LMS_HOME: &str = "https://lms.s.isct.ac.jp/2025/my/";
/// GetAccess's resource list: where a sign-in starts (the agreement page
/// follows) and the page whose portal menu proves a Tokyo Tech identity
/// (`approach/getaccess-cert-page-redirect`).
pub(crate) const GETACCESS_START: &str =
    "https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList?lang=ja";
/// 教務Web's sign-in entry: the page that starts the GetAccess ticket round
/// trip. A deep page opened without it only lands on the portal menu.
pub(crate) const KYOMU_ENTRY: &str = "https://kyomu0.gakumu.titech.ac.jp/Titech/Default.aspx";
/// Where 教務Web lands a signed-in student.
pub(crate) const KYOMU_STUDENT: &str = "/Titech/Student/";

/// How one sign-in ended.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum LoginEnd {
    SignedIn(Snapshot),
    /// The school turned the credentials down.
    Rejected(Kind, String),
    /// The school wants a person on its own page.
    NeedsWeb(Kind, String),
    /// The site showed its maintenance page, with this notice: no verdict
    /// on the credentials.
    Maintenance(String),
    /// No verdict: the network, a server error, no answer in time.
    Unavailable(Kind, String),
    /// The school answered 429: no sign-in until then (`hold`).
    RateLimited(chrono::DateTime<chrono::Utc>),
}

#[derive(Clone, Debug)]
enum Fail {
    Rejected(Kind, &'static str),
    NeedsWeb(Kind, &'static str),
    Maintenance(String),
    Walk(WalkError),
}

impl From<WalkError> for Fail {
    fn from(error: WalkError) -> Self {
        Self::Walk(error)
    }
}

impl From<NetError> for Fail {
    fn from(error: NetError) -> Self {
        Self::Walk(WalkError::Net(error))
    }
}

/// After credentials went out, a page the flow does not know (an error page
/// such as Extic's "Invalid Request") may still sit on a finished sign-in:
/// one SSO with the attempt's own cookies decides (`d/wkdrtx`). Reaching the
/// signed-in site (the LMS dashboard, 教務Web's student top) makes it a
/// sign-in, and nothing is sent again; a maintenance page there ends it as
/// the site's maintenance, never as a refusal.
async fn confirm(
    walk: &Walk<'_>,
    ended: Result<(), Fail>,
    submitted: &AtomicBool,
    profile: SchoolAuthProfile,
) -> Result<(), Fail> {
    let unexpected = match &ended {
        Err(Fail::NeedsWeb(Kind::UnknownPage, _)) | Err(Fail::Walk(WalkError::Off(_))) => true,
        Err(Fail::Walk(WalkError::Http(status))) => *status < 500,
        _ => false,
    };
    if !unexpected || !submitted.load(Ordering::SeqCst) {
        return ended;
    }
    log::info!(target: "app_school::session", "an unexpected page after the credentials; checking whether the sign-in finished");
    let reached = match profile {
        SchoolAuthProfile::Science => super::site::lms_sso(walk).await,
        SchoolAuthProfile::TokyoTech => super::site::getaccess_sso(walk).await,
    };
    match reached {
        Ok(None) => {
            log::info!(target: "app_school::session", "the sign-in had finished after all");
            Ok(())
        }
        Ok(Some(notice)) => Err(Fail::Maintenance(notice)),
        // Also a verdict: the account holds as after any other 429.
        Err(super::site::SsoError::Walk(limited @ WalkError::RateLimited(_))) => {
            Err(Fail::Walk(limited))
        }
        _ => ended,
    }
}

fn finish(
    ended: Result<(), Fail>,
    submitted: &AtomicBool,
    captured: &Mutex<Vec<WebCookie>>,
) -> LoginEnd {
    match ended {
        Ok(()) => {
            let lines = captured
                .lock()
                .map(|lines| lines.clone())
                .unwrap_or_default();
            LoginEnd::SignedIn(Snapshot::from_responses(lines, app_infra::clock::now()))
        }
        Err(Fail::Rejected(kind, what)) => LoginEnd::Rejected(kind, what.into()),
        Err(Fail::NeedsWeb(kind, what)) => LoginEnd::NeedsWeb(kind, what.into()),
        Err(Fail::Maintenance(notice)) => LoginEnd::Maintenance(notice),
        Err(Fail::Walk(WalkError::RateLimited(after))) => LoginEnd::RateLimited(
            super::hold::retry_after(after.as_deref(), app_infra::clock::now()),
        ),
        Err(Fail::Walk(WalkError::Http(status))) if status < 500 => {
            LoginEnd::NeedsWeb(Kind::UnknownPage, format!("the school answered HTTP {status}"))
        }
        Err(Fail::Walk(WalkError::Off(what))) => LoginEnd::NeedsWeb(Kind::UnknownPage, what.into()),
        Err(Fail::Walk(error)) => {
            // After the password went out, a missing answer is the school's
            // to give: it counts as submitted, never as a rejection.
            let kind = if submitted.load(Ordering::SeqCst) {
                Kind::Unanswered
            } else {
                Kind::Network
            };
            LoginEnd::Unavailable(kind, error.to_string())
        }
    }
}

/// A maintenance page of the target site ends the sign-in with its notice,
/// whatever cookies it set: it proves nothing.
fn maintenance(page: &Page) -> Result<(), Fail> {
    match maintenance_notice(&page.url, &page.html) {
        Some(notice) => Err(Fail::Maintenance(notice)),
        None => Ok(()),
    }
}

fn invalid_credentials() -> Fail {
    Fail::Rejected(Kind::InvalidCredentials, "the school did not accept the credentials")
}

/// A page only the person can go on from.
fn unknown_page(what: &'static str) -> Fail {
    Fail::NeedsWeb(Kind::UnknownPage, what)
}

/// Posts a SAML hand-off, only to the LMS's assertion consumer.
pub(super) async fn saml(walk: &Walk<'_>, form: &Form, page: &Page) -> Result<Page, WalkError> {
    let action = Url::parse(&form.action)
        .ok()
        .filter(is_lms_acs)
        .ok_or(WalkError::Off("a SAML form names an address that is not the LMS"))?;
    log::info!(target: "app_school::session", "step: SAML hand-off");
    let step = walk.post(&action, form.fields(), &page.url, false).await?;
    walk.follow(step, &page.url).await
}

fn url(raw: &str) -> Result<Url, WalkError> {
    Url::parse(raw).map_err(|_| WalkError::Off("a fixed school address is invalid"))
}

#[cfg(test)]
#[path = "../../tests/school__session__login.rs"]
mod tests;
