//! How the sessions end: a sign-out and a reset, which delete in a fixed
//! order behind the account barrier, and the app's suspension and shutdown,
//! which keep what is saved.

use super::{owner, Inner, SchoolSessions, PROFILES};
use crate::session::auth::{SchoolAuthError, SchoolAuthProfile};
use app_infra::lock::Guarded;
use app_infra::web_view::WEB_STORE_LIMIT;
use std::sync::Weak;

impl SchoolSessions {
    /// Forgets the account's credentials and signs it out of this device,
    /// behind the account barrier: admission closes, its sign-in and reads
    /// are stopped and waited for (a Connect the school already accepted
    /// included, until its vault write landed), and only then do Core's
    /// cookies, the LMS token, the saved session and every school website of
    /// the web view (both accounts', `clear_web`) go, and last the
    /// credentials. It succeeds only when every step did; otherwise the
    /// credentials stay saved, the error names what is left, and signing out
    /// again redoes every step.
    pub async fn sign_out(&self, profile: SchoolAuthProfile) -> Result<bool, SchoolAuthError> {
        let sessions = self.clone();
        self.0
            .tasks
            .run(async move { sessions.sign_out_owned(profile).await })
            .await
            .map_err(|error| SchoolAuthError::SignOutIncomplete(error.to_string()))?
    }

    async fn sign_out_owned(&self, profile: SchoolAuthProfile) -> Result<bool, SchoolAuthError> {
        // No web write is admitted from here on: the clear covers both
        // accounts.
        self.0.web.close_admission();
        let (closed, mut unfinished) = self.0.close(profile, true).await;
        if !self.0.clear_web().await {
            unfinished.push("the school web sign-ins");
        }
        let forgotten = self.0.forget(&[profile], unfinished).await;
        drop(closed);
        log::info!(target: "app_school::session", "account barrier done profile={profile:?} {forgotten:?}");
        self.0
            .account(profile)
            .identity
            .set_configured(self.0.auth.configured(profile));
        self.0.changed();
        self.0.publish();
        forgotten.map(|()| true)
    }

    /// Clears the sessions of both accounts (a reset), the web view's school
    /// websites too when `web`, and the saved credentials too when
    /// `credentials`, each deleted only once both accounts' operations have
    /// ended, the credentials last and only when everything before them
    /// went: an error names what is left, and resetting again redoes it.
    pub async fn reset(&self, web: bool, credentials: bool) -> Result<(), SchoolAuthError> {
        if web {
            self.0.web.close_admission();
        }
        // Both accounts stay closed until both are clean: one reopened early
        // would sign in while the other is still being cleared.
        let mut closed = Vec::new();
        let mut unfinished = Vec::new();
        for account in &self.0.accounts {
            let (guard, left) = self.0.close(account.profile, credentials).await;
            closed.push(guard);
            unfinished.extend(left);
        }
        if web && !self.0.clear_web().await {
            unfinished.push("the school web sign-ins");
        }
        let forgotten = if credentials {
            self.0.forget(&PROFILES, unfinished).await
        } else if unfinished.is_empty() {
            Ok(())
        } else {
            Err(SchoolAuthError::SignOutIncomplete(unfinished.join(", ")))
        };
        for account in &self.0.accounts {
            account
                .identity
                .set_configured(self.0.auth.configured(account.profile));
        }
        drop(closed);
        log::info!(target: "app_school::session", "sessions reset {forgotten:?}");
        self.0.changed();
        self.0.publish();
        forgotten
    }

    pub fn sign_out_pending(&self, profile: SchoolAuthProfile) -> bool {
        self.0.account(profile).owner.sign_out_pending()
    }

    pub(crate) fn web_cleanup_pending(&self) -> bool {
        PROFILES
            .iter()
            .any(|profile| self.sign_out_pending(*profile))
    }

    /// The system took the background time back: sign-ins stop.
    pub fn suspend(&self) {
        for account in &self.0.accounts {
            account.identity.cancel_flight();
        }
    }

    /// Ends every sign-in and keeps the sites' jars for the next launch.
    pub async fn shutdown(&self) {
        self.suspend();
        for account in &self.0.accounts {
            self.0
                .persist(account.profile, account.owner.generation())
                .await;
        }
        self.0.tasks.close();
        self.0.tasks.wait().await;
    }
}

impl Inner {
    /// The barrier. It closes admission first, then cancels the account's
    /// sign-in and reads and waits for every operation of it (writes run on
    /// to their end), and only then, still closed, deletes Core's identity
    /// and sites, the LMS token and the saved session. It reopens, one
    /// generation on, when the guard drops. The result names what could not
    /// be deleted; the caller deletes the credentials only once nothing is
    /// left (`forget`), so a sign-out that did not finish keeps the account
    /// saved and the person can sign out again.
    async fn close(
        &self,
        profile: SchoolAuthProfile,
        forget: bool,
    ) -> (owner::Closed<'_>, Vec<&'static str>) {
        let account = self.account(profile);
        let closed = account.owner.close().await;
        // Closed: the account's reads are not admitted until it reopens.
        self.changed();
        if forget {
            account.owner.set_sign_out_pending(true);
            if let Err(error) = self.auth.mark_sign_out(profile, true) {
                log::warn!("Sign-out intent could not be saved: {error}");
                return (closed, vec!["the local sign-out record"]);
            }
        }
        account.identity.cancel_flight();
        account.identity.wait_flight().await;
        account.identity.forget();
        for site in &account.sites {
            site.forget();
        }
        self.changed();
        let auth = self.auth.clone();
        let deleted = tokio::task::spawn_blocking(move || {
            let token = auth.delete_moodle_token(profile);
            let session = auth.delete_session(profile);
            (token, session)
        })
        .await;
        let mut unfinished = Vec::new();
        match deleted {
            Ok((token, session)) => {
                if let Err(error) = token {
                    log::warn!(target: "app_school::session", "LMS token not deleted profile={profile:?}: {error}");
                    unfinished.push("the LMS token");
                }
                if let Err(error) = session {
                    log::warn!(target: "app_school::session", "session not deleted profile={profile:?}: {error}");
                    unfinished.push("the saved school session");
                }
            }
            Err(_) => unfinished.push("the saved school session"),
        }
        (closed, unfinished)
    }

    /// Deletes the saved credentials of `profiles`, last of a sign-out or a
    /// reset and only when nothing else is `unfinished`: otherwise they stay,
    /// with the account's sign-out, and the error names what is left.
    async fn forget(
        &self,
        profiles: &[SchoolAuthProfile],
        unfinished: Vec<&'static str>,
    ) -> Result<(), SchoolAuthError> {
        if !unfinished.is_empty() {
            return Err(SchoolAuthError::SignOutIncomplete(unfinished.join(", ")));
        }
        // Each account is done once its own credentials went: one whose
        // delete went through is not left pending because the next failed.
        let auth = self.auth.clone();
        let batch = profiles.to_vec();
        let (done, result) = tokio::task::spawn_blocking(move || {
            let mut done = Vec::new();
            for profile in batch {
                if let Err(error) = auth
                    .delete(profile)
                    .and_then(|_| auth.mark_sign_out(profile, false))
                {
                    return (done, Err(error));
                }
                done.push(profile);
            }
            (done, Ok(()))
        })
        .await
        .map_err(|_| SchoolAuthError::SignOutIncomplete("the saved credentials".into()))?;
        for profile in done {
            self.account(profile).owner.set_sign_out_pending(false);
        }
        result.map_err(|error| SchoolAuthError::SignOutIncomplete(error.to_string()))
    }

    /// Clears every school website from the web view, both accounts', in
    /// order: close both accounts' admission, stop both accounts' views, let
    /// the writes already handed to the platform end (the queue runs them
    /// first), clear, and wait for the platform's confirmation, after which
    /// the store moves one generation on: a web operation begun before it
    /// stops, and the account still signed in has its identity written by
    /// its next one. The caller waits at most `WEB_STORE_LIMIT`; a clear
    /// still queued then runs once the store answers, and the queue admits
    /// no write meanwhile. Whether the platform confirmed it (true without a
    /// web cookie port: there is nothing to clear).
    async fn clear_web(&self) -> bool {
        if !self.web.attached() {
            return true;
        }
        self.web.close_admission();
        let views = self.views.guard().as_ref().and_then(Weak::upgrade);
        if let Some(views) = views {
            views.stop();
        }
        let wait = self.web.clear(&self.tasks);
        match tokio::time::timeout(WEB_STORE_LIMIT, wait).await {
            Ok(Ok(Ok(()))) => {
                log::info!(target: "app_school::session", "school websites cleared");
                true
            }
            Ok(Ok(Err(error))) => {
                log::warn!(target: "app_school::session", "school websites not cleared: {error}");
                false
            }
            Ok(Err(_)) => {
                log::warn!(target: "app_school::session", "school websites not cleared: the queue stopped");
                false
            }
            Err(_) => {
                log::warn!(target: "app_school::session", "school websites not cleared yet; the clear runs once the store answers");
                false
            }
        }
    }
}
