//! Extic: the Science Tokyo ID and password, then the App one-time password,
//! finishing on the LMS dashboard.
use super::{
    super::{
        jar::Jar,
        walk::{is_lms_policy, Page, Walk, WalkError},
        Transport,
    },
    confirm, finish, fresh_otp, maintenance, saml, url, Fail, Kind, LoginEnd, LMS_HOME,
};
use crate::{
    hosts::Host,
    pages::login::{self, Form, SciencePage},
    session::auth::{SchoolAuthProfile, SchoolCredentials},
};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Mutex,
};
use url::Url;

/// Signs in to Extic and finishes on the LMS dashboard. `submitted` turns
/// true just before the password leaves the device: a sign-in stopped after
/// that has been seen by the school.
/// `otp_used` is the account's last submitted one-time password window: a
/// window's code goes out at most once, across sign-ins.
pub(in crate::session) async fn science(
    transport: &dyn Transport,
    credentials: &SchoolCredentials,
    submitted: &AtomicBool,
    otp_used: &AtomicU64,
) -> LoginEnd {
    let jar = Mutex::new(Jar::default());
    let captured = Mutex::new(Vec::new());
    let walk = Walk::new(transport, &jar).capturing(&[Host::ScienceAccount], &captured);
    let ended = science_flow(&walk, credentials, submitted, otp_used).await;
    let ended = confirm(&walk, ended, submitted, SchoolAuthProfile::Science).await;
    finish(ended, submitted, &captured)
}

async fn science_flow(
    walk: &Walk<'_>,
    credentials: &SchoolCredentials,
    submitted: &AtomicBool,
    otp_used: &AtomicU64,
) -> Result<(), Fail> {
    if credentials.username.is_empty() || credentials.password.is_empty() {
        return Err(Fail::Rejected(
            Kind::InvalidCredentials,
            "the Science Tokyo ID or password is missing",
        ));
    }
    // An empty OTP setup (a Connect before App OTP is set up) goes on: the
    // school's pages decide whether an emailed code or the App OTP is next.
    let lms = url(LMS_HOME)?;
    let mut page = walk.get(lms.clone(), None).await?;
    let mut credentials_sent = false;
    let mut otp_sent = false;
    for _ in 0..8 {
        maintenance(&page)?;
        match login::science(&page.html, page.url.as_str()) {
            SciencePage::Credentials(mut form) => {
                if credentials_sent {
                    // Back on the password form after sending it: the
                    // school turned it down. Never send it twice.
                    return Err(Fail::Rejected(
                        Kind::InvalidCredentials,
                        "the school did not accept the credentials",
                    ));
                }
                let action = extic_action(&form)?;
                credentials_sent = true;
                log::info!(target: "app_school::session", "step: Extic ID and password");
                form.set("identifier", &credentials.username);
                form.set("password", &credentials.password);
                submitted.store(true, Ordering::SeqCst);
                // Extic answers a refused password with 401 or 422, the same
                // answer a nameless ID and a locked account get: the
                // credentials' verdict.
                let step = match walk.post(&action, form.fields(), &page.url, true).await {
                    Err(WalkError::Http(401 | 422)) => {
                        return Err(Fail::Rejected(
                            Kind::InvalidCredentials,
                            "the school did not accept the credentials",
                        ))
                    }
                    other => other?,
                };
                let referer = page.url.clone();
                page = walk.follow(step, &referer).await?;
                maintenance(&page)?;
                // A script-answered success names no next page; the second
                // factor's page is fixed.
                if matches!(login::science(&page.html, page.url.as_str()), SciencePage::Other) {
                    page = walk
                        .get(second_factor(&page.url), Some(page.url.clone()))
                        .await?;
                }
            }
            SciencePage::Totp(mut form) => {
                // Back on the code form after sending one: the school turned
                // it down. A factor goes out once per sign-in.
                if otp_sent {
                    return Err(invalid_otp());
                }
                if credentials.otp_secret.is_empty() {
                    return Err(Fail::Rejected(
                        Kind::OtpNeeded,
                        "the school asks for the App one-time password and none was entered",
                    ));
                }
                let action = extic_action(&form)?;
                let used = otp_used.load(Ordering::SeqCst);
                let (window, _) = fresh_otp(&credentials.otp_secret, Some(used))
                    .await
                    .map_err(|_| {
                        Fail::Rejected(Kind::InvalidOtp, "the saved OTP setup is not usable")
                    })?;
                // Recorded before it leaves: a code is never sent twice,
                // whatever this post's answer.
                let before = otp_used.fetch_max(window.from, Ordering::SeqCst);
                debug_assert!(before < window.from, "a one-time password sent twice");
                otp_sent = true;
                log::info!(target: "app_school::session", "step: Extic one-time password");
                form.set("totp", &window.code);
                // Extic answers a refused code with 401 or 422: the verdict.
                submitted.store(true, Ordering::SeqCst);
                let step = match walk.post(&action, form.fields(), &page.url, true).await {
                    Err(WalkError::Http(401 | 422)) => return Err(invalid_otp()),
                    other => other?,
                };
                let referer = page.url.clone();
                page = walk.follow(step, &referer).await?;
            }
            SciencePage::Saml(form) => {
                page = saml(walk, &form, &page).await?;
            }
            SciencePage::EmailOtp => {
                return Err(Fail::NeedsWeb(
                    Kind::EmailOtp,
                    "the school sends the one-time password by email",
                ))
            }
            SciencePage::Other => break,
        }
    }
    // The target is the only proof: nothing here knows what a success
    // response looks like.
    let page = arrive(walk, lms).await?;
    maintenance(&page)?;
    if page.url.host_str() != Some(Host::Moodle.name()) {
        return Err(Fail::NeedsWeb(Kind::UnknownPage, "the sign-in did not end on the LMS"));
    }
    // The credentials passed: only the person can agree to the policies, and
    // the attempt is no failure of the credentials (`accepted_credentials`).
    if is_lms_policy(&page.url) {
        return Err(Fail::NeedsWeb(Kind::LmsPolicy, "the LMS asks to agree to its site policies"));
    }
    // Moodle shows the log-out action only to a signed-in user; a guest
    // session has a MoodleSession cookie too, so the page decides.
    if !page.html.contains("login/logout.php") {
        return Err(Fail::NeedsWeb(Kind::UnknownPage, "the LMS answered as a guest"));
    }
    Ok(())
}

/// The second-factor page Extic shows after the password.
const EXTIC_SECOND_FACTOR: &str = "/auth/session/second_factor";

/// Opens `target` and carries it through any SAML hand-off form the
/// provider answers with: the return trip is the HTTP-POST binding, so the
/// last hop is a page to submit rather than a redirect.
async fn arrive(walk: &Walk<'_>, target: Url) -> Result<Page, WalkError> {
    let mut page = walk.get(target, None).await?;
    for _ in 0..4 {
        let SciencePage::Saml(form) = login::science(&page.html, page.url.as_str()) else {
            break;
        };
        page = saml(walk, &form, &page).await?;
    }
    Ok(page)
}

/// Extic takes the password and the code at its own `/auth/session` forms
/// only.
fn extic_action(form: &Form) -> Result<Url, Fail> {
    Url::parse(&form.action)
        .ok()
        .filter(|action| {
            Host::of(action) == Some(Host::ScienceAccount)
                && action.path().starts_with("/auth/session")
        })
        .ok_or(Fail::NeedsWeb(
            Kind::UnknownPage,
            "the sign-in form posts somewhere other than Extic",
        ))
}

fn second_factor(page: &Url) -> Url {
    let mut url = page.clone();
    url.set_path(EXTIC_SECOND_FACTOR);
    url.set_query(None);
    url.set_fragment(None);
    url
}

fn invalid_otp() -> Fail {
    Fail::Rejected(Kind::InvalidOtp, "the school did not accept the one-time password")
}
