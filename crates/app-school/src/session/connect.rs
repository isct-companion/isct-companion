//! What the person does to get an account signed in: Connect with what they
//! typed, Retry with what is saved, get past the school's own page, or
//! confirm a new one-time password setup.

use super::{
    identity::{Action, Asked, Ended, How},
    walk, SchoolConnectOutcome, SchoolSessionSnapshot, SchoolSessions, SchoolSignInProblem,
    SchoolSignInProblemKind, SignInPresentation,
};
use crate::{
    hosts::Host,
    session::auth::{SchoolAuthError, SchoolAuthProfile, SchoolAuthService, SchoolCredentials},
};
use url::Url;

impl SchoolSessions {
    /// Signs in with `typed`, the person's authoritative input, its blank
    /// fields filled from the saved credentials as the vault holds them
    /// now: it replaces a sign-in that is running, goes through a refusal or
    /// an ordinary hold, and only an acceptance saves anything
    /// (`Inner::save_accepted`). The Connect takes the account's
    /// permit before it reads the vault and holds it until its save landed,
    /// so a sign-out or reset that begins meanwhile waits for it and stops
    /// it (`Stopped`), and nothing it read is saved after one.
    pub async fn connect(
        &self,
        profile: SchoolAuthProfile,
        typed: SchoolCredentials,
    ) -> Result<SchoolConnectOutcome, SchoolAuthError> {
        let ended = self.connect_once(profile, typed).await;
        // However it ended, its turn (`identity::PersonTurn`) is over now:
        // the account no longer says it is signing in.
        self.0.changed();
        self.0.publish();
        ended
    }

    async fn connect_once(
        &self,
        profile: SchoolAuthProfile,
        typed: SchoolCredentials,
    ) -> Result<SchoolConnectOutcome, SchoolAuthError> {
        let inner = &self.0;
        let Some(permit) = inner.account(profile).owner.permit() else {
            return Ok(SchoolConnectOutcome::stopped());
        };
        // The person's Connect replaces the running sign-in at once, before
        // the vault is read: a read that fails leaves none running.
        let turn = inner.account(profile).identity.begin_turn();
        inner.publish();
        let Some(blocking) = inner.account(profile).owner.permit_of(permit.generation()) else {
            return Ok(SchoolConnectOutcome::stopped());
        };
        let auth = inner.auth.clone();
        let credentials = tokio::task::spawn_blocking(move || {
            let _permit = blocking;
            auth.refresh();
            auth.resolve(profile, typed)
        })
        .await
        .map_err(|_| {
            SchoolAuthError::Storage("The saved credentials could not be read.".into())
        })??;
        if permit.is_cancelled() {
            return Ok(SchoolConnectOutcome::stopped());
        }
        inner.restore(profile).await;
        let seen = inner.account(profile).identity.generation();
        let how = How::Person(Asked {
            attempt: turn.attempt,
            account: permit.generation(),
            action: Action::Connect(credentials),
        });
        let ended = inner.sign_in(profile, seen, how).await;
        Ok(self.connect_outcome(profile, ended))
    }

    /// What the Connect form shows of how its sign-in ended.
    fn connect_outcome(
        &self,
        profile: SchoolAuthProfile,
        ended: Result<u64, Ended>,
    ) -> SchoolConnectOutcome {
        let inner = &self.0;
        let refusal_unsaved = |problem: &SchoolSignInProblem| {
            inner.auth.refusal_unsaved(profile)
                && inner.auth.refusal(profile).as_ref() == Some(problem)
        };
        match ended {
            Ok(_) => SchoolConnectOutcome::Connected {
                presentation: SignInPresentation::new("schoolSession.connect.connected", None, []),
            },
            Err(Ended::Refused(problem)) if problem.kind.needs_web() => {
                SchoolConnectOutcome::NeedsWeb {
                    refusal_unsaved: refusal_unsaved(&problem),
                    reason: problem.kind,
                    presentation: SignInPresentation::new(
                        "schoolSession.state.needsWeb",
                        Some(problem.kind),
                        problem.kind.page_recovery(),
                    ),
                }
            }
            Err(Ended::Refused(problem)) => SchoolConnectOutcome::Refused {
                refusal_unsaved: refusal_unsaved(&problem),
                reason: problem.kind,
                presentation: SignInPresentation::new(
                    "schoolSession.state.refused",
                    Some(problem.kind),
                    [],
                ),
            },
            Err(Ended::NotSaved { .. }) => SchoolConnectOutcome::NotSaved {
                presentation: SignInPresentation::new("schoolSession.connect.saveFailed", None, []),
            },
            Err(Ended::Stopped) => SchoolConnectOutcome::stopped(),
            Err(Ended::Unavailable(problem)) => match inner.account(profile).identity.held_firm() {
                Some(hold) => SchoolConnectOutcome::held(&hold),
                None => SchoolConnectOutcome::unreachable(Some(problem.kind)),
            },
            Err(Ended::Offline) => {
                SchoolConnectOutcome::unreachable(Some(SchoolSignInProblemKind::Network))
            }
            Err(Ended::NotConfigured) => SchoolConnectOutcome::unreachable(None),
        }
    }

    /// One foreground attempt with the credentials saved now, through a
    /// refusal or an ordinary hold. Saved credentials are read again first, so a
    /// password changed on another device is found here. Like a Connect it
    /// holds the account's permit from that read to its end: a sign-out or
    /// reset running or begun meanwhile stops it.
    pub async fn retry(&self, profile: SchoolAuthProfile) -> SchoolSessionSnapshot {
        self.retry_once(profile).await;
        self.0.changed();
        self.snapshot()
    }

    async fn retry_once(&self, profile: SchoolAuthProfile) {
        let inner = &self.0;
        let account = inner.account(profile);
        let Some(permit) = account.owner.permit() else {
            return;
        };
        let turn = account.identity.begin_turn();
        inner.publish();
        let Some(blocking) = account.owner.permit_of(permit.generation()) else {
            return;
        };
        let auth = inner.auth.clone();
        let read = tokio::task::spawn_blocking(move || {
            let _permit = blocking;
            auth.refresh();
            auth.sign_in_credentials(profile)
        })
        .await;
        if permit.is_cancelled() {
            return;
        }
        // A read that failed says nothing about whether credentials are
        // saved; the sign-in ends on it, and the snapshot says why.
        let credentials = match read {
            Ok(Ok(saved)) => Ok(saved.map(|saved| saved.credentials)),
            Ok(Err(error)) => Err(error.to_string()),
            Err(_) => Err("the vault read did not finish".to_owned()),
        };
        inner.restore(profile).await;
        if let Ok(saved) = &credentials {
            if !turn.set_configured(saved.is_some()) {
                return;
            }
        }
        let generation = account.identity.generation();
        let how = How::Person(Asked {
            attempt: turn.attempt,
            account: permit.generation(),
            action: Action::Retry(credentials),
        });
        let _ = inner.sign_in(profile, generation, how).await;
    }

    /// A school page of `profile` showed signed in at `url` (the browser
    /// engine). A refusal kept because the school stopped at a page of its
    /// own after accepting the credentials goes once `url` is past that page
    /// (the LMS past its site policies), so Core signs in by itself again. A
    /// refusal of the credentials themselves stays.
    pub(crate) async fn passed_on_web(&self, profile: SchoolAuthProfile, url: &Url) {
        let inner = &self.0;
        let passed = Host::of(url) == Some(Host::Moodle)
            && !walk::is_lms_policy(url)
            && (inner.auth.refusal(profile))
                .is_some_and(|problem| problem.kind.accepted_credentials());
        let Some(permit) = passed.then(|| self.permit(profile)).flatten() else {
            return;
        };
        let auth = inner.auth.clone();
        let lifted = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            auth.lift_refusal(profile)
        })
        .await;
        log::info!(target: "app_school::session", "the person got past the school's page on the web profile={profile:?} {lifted:?}");
        inner.changed();
        inner.publish();
    }

    /// Run enrollment vault I/O for the same account generation as the
    /// visible operation, ordered with Connect's credential commits.
    pub(crate) async fn otp_vault<T: Send + 'static>(
        &self,
        generation: u64,
        work: impl FnOnce(&SchoolAuthService) -> Result<T, crate::session::auth::EnrollmentError>
            + Send
            + 'static,
    ) -> Result<T, crate::session::auth::EnrollmentError> {
        use crate::session::auth::EnrollmentError;
        let account = self.0.account(SchoolAuthProfile::Science);
        let _commit = account.commit.lock().await;
        let permit = account
            .owner
            .permit_of(generation)
            .ok_or(EnrollmentError::Stopped)?;
        let auth = self.0.auth.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work(&auth)
        })
        .await
        .map_err(|_| EnrollmentError::Storage)?
    }

    pub(crate) async fn confirm_otp(
        &self,
        generation: u64,
        id: String,
    ) -> Result<(), crate::session::auth::EnrollmentError> {
        use crate::session::auth::EnrollmentError;
        let account = self.0.account(SchoolAuthProfile::Science);
        let commit = account.commit.lock().await;
        let permit = account
            .owner
            .permit_of(generation)
            .ok_or(EnrollmentError::Stopped)?;
        // A Connect started with the previous seed may not overwrite the
        // new seed after the registration verdict has been saved.
        let turn = account.identity.begin_turn();
        self.0.publish();
        let auth = self.0.auth.clone();
        let saved = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            auth.confirm_enrollment(&id)
        })
        .await
        .map_err(|_| EnrollmentError::Storage)?;
        if let Ok(configured) = saved {
            turn.set_configured(configured);
        }
        drop(turn);
        drop(commit);
        self.0.changed();
        self.0.publish();
        saved.map(|_| ())
    }
}
