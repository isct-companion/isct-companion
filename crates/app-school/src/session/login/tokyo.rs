//! GetAccess: the Tokyo Tech account and password, then the Matrix challenge,
//! finishing on the resource list.
use super::{
    super::{
        jar::Jar,
        walk::{is_rejection, Page, Step, Walk},
        Transport,
    },
    confirm, finish, maintenance, url, Fail, Kind, LoginEnd, GETACCESS_START,
};
use crate::{
    hosts::Host,
    pages::login::{self, Form, ResourceList, TokyoPage},
    session::auth::{SchoolAuthProfile, SchoolCredentials},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use url::Url;

/// Signs in through GetAccess, answers the Matrix challenge, and finishes on
/// GetAccess's resource list with its portal menu (`approach/getaccess-cert-page-redirect`).
pub(in crate::session) async fn tokyo(
    transport: &dyn Transport,
    credentials: &SchoolCredentials,
    submitted: &AtomicBool,
) -> LoginEnd {
    let jar = Mutex::new(Jar::default());
    let captured = Mutex::new(Vec::new());
    let walk =
        Walk::new(transport, &jar).capturing(&[Host::GetAccess, Host::GetAccessRouter], &captured);
    let ended = tokyo_flow(&walk, credentials, submitted).await;
    let ended = confirm(&walk, ended, submitted, SchoolAuthProfile::TokyoTech).await;
    finish(ended, submitted, &captured)
}

async fn tokyo_flow(
    walk: &Walk<'_>,
    credentials: &SchoolCredentials,
    submitted: &AtomicBool,
) -> Result<(), Fail> {
    if credentials.username.is_empty() || credentials.password.is_empty() {
        return Err(Fail::Rejected(
            Kind::InvalidCredentials,
            "the Tokyo Tech account or password is missing",
        ));
    }
    let mut page = walk.get(url(GETACCESS_START)?, None).await?;
    let mut password_sent = false;
    let mut matrix_sent = false;
    let mut method_sent = false;
    for _ in 0..8 {
        maintenance(&page)?;
        match login::tokyo(&page.html, page.url.as_str()) {
            TokyoPage::Agreement { password_url } => {
                if password_sent {
                    return Err(Fail::NeedsWeb(
                        Kind::UnknownPage,
                        "the portal showed the agreement again",
                    ));
                }
                log::info!(target: "app_school::session", "step: GetAccess agreement");
                let next = Url::parse(&password_url).map_err(|_| {
                    Fail::NeedsWeb(Kind::UnknownPage, "the agreement names no usable login")
                })?;
                if Host::of(&next) != Some(Host::GetAccess) {
                    return Err(Fail::NeedsWeb(
                        Kind::UnknownPage,
                        "the agreement points away from GetAccess",
                    ));
                }
                page = walk.get(next, Some(page.url.clone())).await?;
            }
            TokyoPage::Credentials(mut form) => {
                if password_sent {
                    return Err(Fail::Rejected(
                        Kind::InvalidCredentials,
                        "the school did not accept the credentials",
                    ));
                }
                let action = getaccess_action(&form)?;
                password_sent = true;
                log::info!(target: "app_school::session", "step: GetAccess account and password");
                // The portal rejects any lowercase letter in the name.
                form.set("usr_name", &credentials.username.to_ascii_uppercase());
                form.set("usr_password", &credentials.password);
                submitted.store(true, Ordering::SeqCst);
                page =
                    tokyo_step(walk, &form, &action, &page.url, Kind::InvalidCredentials).await?;
            }
            TokyoPage::Matrix(mut challenge) => {
                if matrix_sent {
                    return Err(invalid_matrix());
                }
                let action = getaccess_action(&challenge.form)?;
                matrix_sent = true;
                if !challenge.answer(&credentials.matrix) {
                    return Err(Fail::Rejected(
                        Kind::InvalidMatrix,
                        "the saved Matrix is not 7 rows of 10 letters",
                    ));
                }
                log::info!(
                    target: "app_school::session",
                    "step: Matrix challenge ({} cells)",
                    challenge.cells.len()
                );
                submitted.store(true, Ordering::SeqCst);
                page = tokyo_step(walk, &challenge.form, &action, &page.url, Kind::InvalidMatrix)
                    .await?;
            }
            // A wrong Matrix answer is a 200 with the one-time password page
            // again, not an error page.
            TokyoPage::MethodPicker(_) | TokyoPage::NeedsOtp if matrix_sent => {
                return Err(invalid_matrix())
            }
            TokyoPage::MethodPicker(form) => {
                if method_sent {
                    return Err(Fail::NeedsWeb(
                        Kind::UnknownPage,
                        "the portal asked for the verification method again",
                    ));
                }
                let action = getaccess_action(&form)?;
                method_sent = true;
                log::info!(target: "app_school::session", "step: choose Matrix authentication");
                page =
                    tokyo_step(walk, &form, &action, &page.url, Kind::InvalidCredentials).await?;
            }
            TokyoPage::PasswordChange => {
                return Err(Fail::NeedsWeb(
                    Kind::PasswordChange,
                    "the portal asks for a new password",
                ))
            }
            TokyoPage::NeedsOtp => {
                return Err(Fail::NeedsWeb(
                    Kind::UnknownPage,
                    "the portal asks for a one-time password",
                ))
            }
            TokyoPage::Other => break,
        }
    }
    // GetAccess decides (approach/getaccess-cert-page-redirect): the sign-in is done once its resource
    // list shows the portal menu. 教務Web is a site of its own, whose
    // session its own instance builds from the identity.
    let mut verdict = login::resource_list(&page.html, page.url.as_str());
    if verdict != ResourceList::SignedIn {
        let list = walk
            .get(url(GETACCESS_START)?, Some(page.url.clone()))
            .await?;
        maintenance(&list)?;
        verdict = login::resource_list(&list.html, list.url.as_str());
    }
    match verdict {
        ResourceList::SignedIn => Ok(()),
        ResourceList::SignedOut => Err(Fail::NeedsWeb(
            Kind::UnknownPage,
            "GetAccess sent the sign-in back to its sign-in page",
        )),
        ResourceList::Unknown => {
            Err(Fail::NeedsWeb(Kind::UnknownPage, "the sign-in did not end on the portal menu"))
        }
    }
}

/// One GetAccess post: a rejection is a redirect to the portal's own top
/// page or a `Message=fail` answer, which name the step that failed.
async fn tokyo_step(
    walk: &Walk<'_>,
    form: &Form,
    action: &Url,
    referer: &Url,
    refused: Kind,
) -> Result<Page, Fail> {
    match walk.post(action, form.fields(), referer, false).await? {
        Step::Page(page) => Ok(page),
        Step::Redirect(to) if is_rejection(&to) => {
            Err(Fail::Rejected(refused, "the school turned the sign-in down"))
        }
        Step::Redirect(to) => Ok(walk.get(to, Some(referer.clone())).await?),
    }
}

/// GetAccess takes the password and the Matrix at its own hosts only.
fn getaccess_action(form: &Form) -> Result<Url, Fail> {
    Url::parse(&form.action)
        .ok()
        .filter(|action| matches!(Host::of(action), Some(Host::GetAccess | Host::GetAccessRouter)))
        .ok_or(Fail::NeedsWeb(
            Kind::UnknownPage,
            "the sign-in form posts somewhere other than GetAccess",
        ))
}

fn invalid_matrix() -> Fail {
    Fail::Rejected(Kind::InvalidMatrix, "the school did not accept the Matrix answer")
}
