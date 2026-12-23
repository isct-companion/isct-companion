//! The school accounts and the school pages: signing in and out, the attached
//! web view and the looks its pages take from this device's settings.
use super::Core;
#[cfg(feature = "agent")]
use crate::account_setup::{SetupProgress, SetupStep};
use crate::{
    events::EventSink,
    workspace::{WorkspaceCommit, WorkspaceIntent},
};
use app_infra::{diagnostics, web_view::SharedStore};
use app_local::store::DataError;
use app_rules::{
    error::{Coded, ErrorCode},
    school::{site::SchoolSite, styles::SITES},
    views::preferences::Preference,
};
#[cfg(feature = "agent")]
use app_school::browser::SchoolWebEvent;
use app_school::{
    browser::{Browser, SchoolBrowserEngine, SchoolBrowserError, SchoolWebEvents},
    session::{
        auth::{SchoolAuthError, SchoolAuthProfile, SchoolCredentials, SchoolOtpCode},
        SchoolConnectOutcome, SchoolSessionSnapshot,
    },
};
use std::sync::Arc;

impl Core {
    /// Attaches the shell's school web view: the pages the person opens.
    pub fn attach_school_browser(
        &self,
        browser: Arc<dyn Browser<SchoolSite>>,
    ) -> Result<SchoolBrowserEngine, SchoolBrowserError> {
        let mut owner = self
            .school_browser
            .lock()
            .map_err(|_| SchoolBrowserError::Stopped)?;
        if owner.is_some() {
            return Err(SchoolBrowserError::InvalidInput(
                "School browser is already attached.".into(),
            ));
        }
        let events = self.events.clone();
        #[cfg(feature = "agent")]
        let setup = self.account_setup.clone();
        let events: SchoolWebEvents = Arc::new(move |event| {
            #[cfg(feature = "agent")]
            if let SchoolWebEvent::Page(page) = &event {
                if page.site == SchoolSite::SciencePortal {
                    setup.enrollment(page.otp.as_ref().map(|otp| otp.stage));
                }
            }
            if let Some(events) = &events {
                let _ = events.emit(event.into());
            }
        });
        let engine = SchoolBrowserEngine::new(
            self.sessions.clone(),
            self.hand_in_uploads.clone(),
            events,
            browser,
        )?;
        let plan = self.sync.hints();
        engine.on_kyomu_left(Arc::new(move || plan.kyomu_web_left()));
        let (plan, store) = (self.sync.hints(), self.store.clone());
        engine.on_hand_in_left(Arc::new(move |activity| {
            match store.lms_course_of(activity) {
                Ok(Some(course)) => plan.hand_in_left(course),
                Ok(None) => {}
                Err(error) => diagnostics::report("school_browser", &error),
            }
        }));
        *owner = Some(engine.clone());
        Ok(engine)
    }

    /// The shell's port into the web view's cookie store, where Core writes
    /// an account's identity before a web operation opens a school page, and
    /// clears the school websites on a sign-out.
    pub fn attach_web_cookies(&self, seed: Arc<dyn SharedStore>) {
        self.sessions.attach_web(seed);
    }

    pub fn school_browser(&self) -> Result<SchoolBrowserEngine, SchoolBrowserError> {
        self.school_browser
            .lock()
            .map_err(|_| SchoolBrowserError::Stopped)?
            .clone()
            .ok_or_else(|| SchoolBrowserError::Platform("School browser is unavailable.".into()))
    }

    /// Gives the school browser what this device applies to every site's
    /// pages (`DataService::school_page_customization`), which reloads the
    /// open ones a change reaches. Every shell calls it before it opens a
    /// school site: a view passes through other sites' pages.
    pub fn apply_school_page_styles(&self) {
        let Ok(browser) = self.school_browser() else {
            return;
        };
        for site in SITES {
            let applied = self
                .store
                .school_page_customization(site)
                .map_err(|error| error.to_string())
                .and_then(|styles| {
                    browser
                        .set_customization(site, styles)
                        .map_err(|error| error.to_string())
                });
            if let Err(error) = applied {
                log::warn!("[school-web] styles did not reach {site:?}: {error}");
            }
        }
    }

    /// The styles switch the page in front of `site` shows
    /// (`SchoolWebPage::styles`): turns this device's styles for the site the
    /// page belongs to on or off, the same setting as in Settings, and the
    /// page shows the change at once.
    pub fn set_school_page_styles(
        &self,
        site: SchoolSite,
        on: bool,
    ) -> Result<WorkspaceCommit, DataError> {
        let site = self
            .school_browser()
            .map_or(site, |browser| browser.styled_site(site));
        let commit = self.workspace.commit(WorkspaceIntent::SetPreferences {
            changes: vec![Preference::SiteStylesOn { site, on }],
        })?;
        self.apply_school_page_styles();
        Ok(commit)
    }

    /// The one way a shell connects a school account: sign in over HTTP
    /// with the entered credentials (blank fields keep what is saved),
    /// through any refusal on record and in place of a sign-in running. They
    /// are saved, and reach the synchronized Keychain item and cloud sync,
    /// only once the school accepts them; anything else is the Connect
    /// form's to show and changes nothing.
    pub async fn connect_school(
        &self,
        profile: SchoolAuthProfile,
        credentials: SchoolCredentials,
    ) -> Result<SchoolConnectOutcome, CredentialMutationError> {
        // Blank fields fill from what the vault holds now, under the
        // account's permit (`SchoolSessions::connect`).
        let outcome = self.sessions.connect(profile, credentials).await?;
        #[cfg(feature = "agent")]
        self.account_setup.connected(profile, &outcome);
        Ok(outcome)
    }

    /// The step of the account form an agent asked for, once.
    #[cfg(feature = "agent")]
    pub fn take_account_setup(&self) -> Option<SetupStep> {
        self.account_setup.take()
    }

    /// How far the person got in the form of `profile`.
    #[cfg(feature = "agent")]
    pub fn report_account_setup(&self, profile: SchoolAuthProfile, progress: SetupProgress) {
        self.account_setup.report(profile, progress);
    }

    /// The person's Retry: one sign-in with the credentials saved now, read
    /// again first.
    pub async fn retry_school(&self, profile: SchoolAuthProfile) -> SchoolSessionSnapshot {
        self.sessions.retry(profile).await
    }

    /// Forgets the account's credentials and signs it out of this device:
    /// once every operation of the account has ended, the credentials,
    /// Core's session, the LMS token and the school websites in the web
    /// view go (`SchoolSessions::sign_out`).
    pub async fn delete_credentials(
        &self,
        profile: SchoolAuthProfile,
    ) -> Result<bool, CredentialMutationError> {
        self.owner_gate.close();
        Ok(self.sessions.sign_out(profile).await?)
    }

    /// Both accounts' sessions as shells render them.
    pub fn school_session(&self) -> SchoolSessionSnapshot {
        self.sessions.snapshot()
    }

    /// Local, foreground read of the saved Science Tokyo account's current App OTP.
    pub fn school_otp_code(&self) -> Result<Option<SchoolOtpCode>, SchoolAuthError> {
        let Some(permit) = self.sessions.permit(SchoolAuthProfile::Science) else {
            return Ok(None);
        };
        let code = self.auth.current_otp()?;
        Ok(code.filter(|_| !permit.is_cancelled()))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CredentialMutationError {
    #[error(transparent)]
    Auth(#[from] SchoolAuthError),
    #[error(transparent)]
    Browser(#[from] SchoolBrowserError),
}

impl Coded for CredentialMutationError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Auth(error) => error.code(),
            Self::Browser(error) => error.code(),
        }
    }
}
