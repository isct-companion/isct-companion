//! The identity of an account, from a sign-in by hand to Core and from Core
//! to the resident views, never from those back to Core.
//!
//! The app has one user: the saved account and the one signed in by hand on
//! a school page are the same person's, so an account has one identity, the
//! one the school accepted last, whoever brought it. The web's site sessions
//! are the engine's alone: a site makes its own from the identity by SSO.
//!
//! Sign-in by hand → Core: what its own store holds once the provider's
//! portal arrived, checked with one SSO and stamped with the account
//! generation it was asked in: one a barrier moved past is dropped
//! (`accept_web_sign_in`).
//!
//! Core → views: that identity at once, and, where the engine forgets session
//! cookies when the process ends (`volatile-web-sessions`), the saved one,
//! unless the school found it invalid, before the first page an account opens
//! in a process and without a verification (`seed_cold`).

use super::site::Walked;
use super::{
    cookies::{self, same_identity},
    Inner, SchoolSessions, Snapshot, WebStop, WebWrite,
};
use crate::session::auth::SchoolAuthProfile;
use app_infra::web_view::{WebCookie, WebCookieRead};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

impl SchoolSessions {
    pub(crate) async fn accept_web_sign_in(
        &self,
        profile: SchoolAuthProfile,
        reads: &[app_infra::web_view::WebCookieRead],
    ) -> bool {
        self.0.accept_web_sign_in(profile, reads).await
    }

    pub(crate) async fn seed_cold(
        &self,
        profile: SchoolAuthProfile,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<Option<(WebWrite, u64)>, WebStop> {
        self.0.seed_cold(profile, cancel).await
    }

    #[cfg(feature = "volatile-web-sessions")]
    pub(crate) async fn cold_refused(&self, profile: SchoolAuthProfile, generation: u64) {
        self.0.cold_refused(profile, generation).await;
    }
}

impl Inner {
    /// The school accepted the identity among `cookies`: it is the account's.
    async fn take_web(&self, profile: SchoolAuthProfile, generation: u64, cookies: &[WebCookie]) {
        let account = self.account(profile);
        let Some(permit) = account.owner.permit_of(generation) else {
            log::info!(target: "app_school::session", "web cookies of an ended account generation dropped profile={profile:?}");
            return;
        };
        self.restore(profile).await;
        let cookies = cookies::identity(profile, cookies);
        if cookies.is_empty() {
            return;
        }
        let changed = match account.identity.current() {
            // The person signed in with Core's own: the school confirmed it.
            Some((shared, held)) if same_identity(&shared.cookies, &cookies) => {
                account.identity.confirm(held)
            }
            _ => {
                let adopted = account.identity.adopt(Snapshot { cookies });
                log::info!(target: "app_school::session", "signed in by hand; its identity is the account's profile={profile:?} generation={adopted}");
                true
            }
        };
        self.changed();
        self.publish();
        drop(permit);
        if changed {
            self.persist(profile, generation).await;
        }
    }

    /// The person signed in by hand in a store of its own, which holds
    /// `reads` now: one SSO from them decides, and only the school sending it
    /// back to the sign-in turns them down. Answers whether they are the
    /// account's identity from now on.
    async fn accept_web_sign_in(
        &self,
        profile: SchoolAuthProfile,
        reads: &[WebCookieRead],
    ) -> bool {
        let generation = self.account(profile).owner.generation();
        let cookies: Vec<WebCookie> = reads.iter().map(WebCookieRead::cookie).collect();
        let cookies = cookies::identity(profile, &cookies);
        if cookies.is_empty() {
            return false;
        }
        let read = Snapshot { cookies };
        let walked =
            tokio::time::timeout(super::VERIFY_DEADLINE, self.check_sso(profile, &read)).await;
        let cookies = match walked {
            Ok(Walked::SignIn) => return false,
            Ok(Walked::Ready(fresh)) => fresh.cookies,
            Ok(Walked::Failed) | Err(_) => read.cookies,
        };
        self.take_web(profile, generation, &cookies).await;
        self.account(profile)
            .identity
            .usable()
            .is_some_and(|(held, _)| same_identity(&held.cookies, &cookies))
    }

    /// The write of the saved identity into a cold view, and its generation;
    /// `None` when there is nothing to write.
    async fn seed_cold(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        cancel: CancellationToken,
    ) -> Result<Option<(WebWrite, u64)>, WebStop> {
        self.restore(profile).await;
        let Some((_, identity)) = self.account(profile).identity.usable() else {
            return Ok(None);
        };
        log::info!(target: "app_school::session", "writing the saved identity into a cold view profile={profile:?} identity={identity}");
        let write = self.seed(profile, identity, cancel, |sessions, profile, identity| {
            let (snapshot, current) = sessions.account(profile).identity.usable()?;
            (current == identity).then_some(snapshot)
        })?;
        Ok(Some((write, identity)))
    }

    /// A cold view landed on the identity provider's sign-in page with
    /// identity `generation` written: it is no identity any more.
    #[cfg(feature = "volatile-web-sessions")]
    async fn cold_refused(&self, profile: SchoolAuthProfile, generation: u64) {
        let account = self.account(profile);
        log::info!(target: "app_school::session", "the web refused the written identity profile={profile:?} generation={generation}");
        account.identity.invalidate(generation);
        self.changed();
        self.publish();
        self.persist(profile, account.owner.generation()).await;
    }
}

#[cfg(all(test, feature = "volatile-web-sessions"))]
#[path = "../tests/school__session__exchange.rs"]
mod tests;
