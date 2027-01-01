//! GetAccess: the Tokyo Tech account and password, then the Matrix challenge,
//! finishing on the resource list.
use super::{
    super::{
        jar::Jar,
        walk::{is_rejection, Page, Step, Walk},
        Transport,
    },
    confirm, finish, invalid_credentials, maintenance, unknown_page, url, Fail, Kind, LoginEnd,
    GETACCESS_START,
};
use crate::{
    hosts::Host,
    pages::login::{self, Form, MatrixChallenge, ResourceList, TokyoPage},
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
    let sign_in = TokyoSignIn {
        walk: &walk,
        credentials,
        submitted,
        password_sent: false,
        matrix_sent: false,
        method_sent: false,
    };
    let ended = sign_in.run().await;
    let ended = confirm(&walk, ended, submitted, SchoolAuthProfile::TokyoTech).await;
    finish(ended, submitted, &captured)
}

/// One sign-in at GetAccess, with what it sent already: the password and the
/// Matrix answer go out once each.
struct TokyoSignIn<'a> {
    walk: &'a Walk<'a>,
    credentials: &'a SchoolCredentials,
    submitted: &'a AtomicBool,
    password_sent: bool,
    matrix_sent: bool,
    method_sent: bool,
}

impl TokyoSignIn<'_> {
    async fn run(mut self) -> Result<(), Fail> {
        if self.credentials.username.is_empty() || self.credentials.password.is_empty() {
            return Err(Fail::Rejected(
                Kind::InvalidCredentials,
                "the Tokyo Tech account or password is missing",
            ));
        }

        let mut page = self.walk.get(url(GETACCESS_START)?, None).await?;
        for _ in 0..8 {
            maintenance(&page)?;
            page = match login::tokyo(&page.html, page.url.as_str()) {
                TokyoPage::Agreement { password_url } => {
                    self.open_password_login(&password_url, &page).await?
                }
                TokyoPage::Credentials(form) => self.send_password(form, &page).await?,
                TokyoPage::Matrix(challenge) => self.answer_matrix(challenge, &page).await?,
                // A wrong Matrix answer is a 200 with the one-time password page
                // again, not an error page.
                TokyoPage::MethodPicker(_) | TokyoPage::NeedsOtp if self.matrix_sent => {
                    return Err(invalid_matrix())
                }
                TokyoPage::MethodPicker(form) => self.choose_matrix(&form, &page).await?,
                TokyoPage::PasswordChange => {
                    return Err(Fail::NeedsWeb(
                        Kind::PasswordChange,
                        "the portal asks for a new password",
                    ))
                }
                TokyoPage::NeedsOtp => {
                    return Err(unknown_page("the portal asks for a one-time password"))
                }
                TokyoPage::Other => break,
            };
        }

        self.check_signed_in(&page).await
    }

    /// Goes on from the agreement page to the login its button opens.
    async fn open_password_login(&self, address: &str, page: &Page) -> Result<Page, Fail> {
        if self.password_sent {
            return Err(unknown_page("the portal showed the agreement again"));
        }
        log::info!(target: "app_school::session", "step: GetAccess agreement");
        let next =
            Url::parse(address).map_err(|_| unknown_page("the agreement names no usable login"))?;
        if Host::of(&next) != Some(Host::GetAccess) {
            return Err(unknown_page("the agreement points away from GetAccess"));
        }
        Ok(self.walk.get(next, Some(page.url.clone())).await?)
    }

    async fn send_password(&mut self, mut form: Form, page: &Page) -> Result<Page, Fail> {
        if self.password_sent {
            return Err(invalid_credentials());
        }
        let action = getaccess_action(&form)?;
        self.password_sent = true;
        log::info!(target: "app_school::session", "step: GetAccess account and password");
        // The portal rejects any lowercase letter in the name.
        form.set("usr_name", &self.credentials.username.to_ascii_uppercase());
        form.set("usr_password", &self.credentials.password);
        self.submitted.store(true, Ordering::SeqCst);
        self.submit(&action, &form, page, Kind::InvalidCredentials)
            .await
    }

    async fn answer_matrix(
        &mut self,
        mut challenge: MatrixChallenge,
        page: &Page,
    ) -> Result<Page, Fail> {
        if self.matrix_sent {
            return Err(invalid_matrix());
        }
        let action = getaccess_action(&challenge.form)?;
        self.matrix_sent = true;
        if !challenge.answer(&self.credentials.matrix) {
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
        self.submitted.store(true, Ordering::SeqCst);
        self.submit(&action, &challenge.form, page, Kind::InvalidMatrix)
            .await
    }

    async fn choose_matrix(&mut self, form: &Form, page: &Page) -> Result<Page, Fail> {
        if self.method_sent {
            return Err(unknown_page("the portal asked for the verification method again"));
        }
        let action = getaccess_action(form)?;
        self.method_sent = true;
        log::info!(target: "app_school::session", "step: choose Matrix authentication");
        self.submit(&action, form, page, Kind::InvalidCredentials)
            .await
    }

    /// One GetAccess post: a rejection is a redirect to the portal's own top
    /// page or a `Message=fail` answer, which name the step that failed.
    async fn submit(
        &self,
        action: &Url,
        form: &Form,
        page: &Page,
        refused: Kind,
    ) -> Result<Page, Fail> {
        match self
            .walk
            .post(action, form.fields(), &page.url, false)
            .await?
        {
            Step::Page(page) => Ok(page),
            Step::Redirect(to) if is_rejection(&to) => {
                Err(Fail::Rejected(refused, "the school turned the sign-in down"))
            }
            Step::Redirect(to) => Ok(self.walk.get(to, Some(page.url.clone())).await?),
        }
    }

    /// GetAccess decides (approach/getaccess-cert-page-redirect): the sign-in is
    /// done once its resource list shows the portal menu, on `page` or opened
    /// now. 教務Web is a site of its own, whose session its own instance builds
    /// from the identity.
    async fn check_signed_in(&self, page: &Page) -> Result<(), Fail> {
        let mut verdict = login::resource_list(&page.html, page.url.as_str());
        if verdict != ResourceList::SignedIn {
            let list = self
                .walk
                .get(url(GETACCESS_START)?, Some(page.url.clone()))
                .await?;
            maintenance(&list)?;
            verdict = login::resource_list(&list.html, list.url.as_str());
        }
        match verdict {
            ResourceList::SignedIn => Ok(()),
            ResourceList::SignedOut => {
                Err(unknown_page("GetAccess sent the sign-in back to its sign-in page"))
            }
            ResourceList::Unknown => {
                Err(unknown_page("the sign-in did not end on the portal menu"))
            }
        }
    }
}

/// GetAccess takes the password and the Matrix at its own hosts only.
fn getaccess_action(form: &Form) -> Result<Url, Fail> {
    Url::parse(&form.action)
        .ok()
        .filter(|action| matches!(Host::of(action), Some(Host::GetAccess | Host::GetAccessRouter)))
        .ok_or(unknown_page("the sign-in form posts somewhere other than GetAccess"))
}

fn invalid_matrix() -> Fail {
    Fail::Rejected(Kind::InvalidMatrix, "the school did not accept the Matrix answer")
}
