//! The identity Core and the web view give each other. Where the engine keeps
//! session cookies in memory only (`web-cookie-records`: macOS, Windows and
//! iOS) Core keeps it for the web, from any page that landed signed in, and
//! opens the first view of a process with it; Android's `CookieManager` keeps
//! its own. A sign-in by hand, which has a store of its own, is read and
//! written into the views' store on every platform (`accept_web_sign_in`).
//!
//! The app has one user: the saved account and the one signed in by hand on
//! a school page are the same person's, so an account has one identity, the
//! one the school accepted last, whoever brought it. The web's site sessions
//! are the engine's alone: a site makes its own from the identity by SSO.
//!
//! Web → Core: when a school page lands signed in after a hop through the
//! identity provider, the identity is read back (`WebCookieSeed::read`),
//! stamped with the account generation it was asked in: one a barrier moved
//! past is dropped. All views of an account share the identity provider's
//! one session cookie (Extic's `_exgen_idp_session` keeps its name before the
//! password, after it and once signed in), so what the store holds at any
//! other moment may be half a sign-in and is not read (`p4jdj5`).
//!
//! Core → web: a cold web view (no view of the account opened a page in this
//! process) gets the identity, unless the school found it invalid, before
//! its first page and without a verification (`seed_cold`).

use super::site::Walked;
use super::{
    cookies::{self, same_identity, WebCookieRead},
    Inner, Snapshot, WebCookie, WebStop, WebWrite,
};
use crate::school_auth::SchoolAuthProfile;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

impl Inner {
    /// A page of `profile` just landed signed in after the identity provider:
    /// the school accepted the identity the web's store holds now.
    #[cfg(feature = "web-cookie-records")]
    pub(super) async fn read_web_identity(&self, profile: SchoolAuthProfile) {
        let generation = self.account(profile).owner.generation();
        let wait = self.web.read(&self.tasks);
        let reads = match tokio::time::timeout(super::WEB_STORE_LIMIT, wait).await {
            Ok(Ok(Ok(reads))) => reads,
            Ok(Ok(Err(error))) => {
                log::warn!(target: "app_core::school_session", "web cookies not read: {error}");
                return;
            }
            _ => {
                log::warn!(target: "app_core::school_session", "web cookies not read in time");
                return;
            }
        };
        let cookies: Vec<WebCookie> = reads.iter().map(WebCookieRead::cookie).collect();
        self.take_web(profile, generation, &cookies).await;
    }

    pub(super) async fn take_web(
        &self,
        profile: SchoolAuthProfile,
        generation: u64,
        cookies: &[WebCookie],
    ) {
        let account = self.account(profile);
        let Some(permit) = account.owner.permit_of(generation) else {
            log::info!(target: "app_core::school_session", "web cookies of an ended account generation dropped profile={profile:?}");
            return;
        };
        self.restore(profile).await;
        let cookies = cookies::identity(profile, cookies);
        if cookies.is_empty() {
            return;
        }
        let changed = match account.identity.current() {
            // The web holds Core's identity: the landing confirms it.
            Some((shared, held)) if same_identity(&shared.cookies, &cookies) => {
                account.identity.confirm(held)
            }
            _ => {
                let adopted = account.identity.adopt(Snapshot { cookies });
                log::info!(target: "app_core::school_session", "the web signed in; its identity is the account's profile={profile:?} generation={adopted}");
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
    pub(super) async fn accept_web_sign_in(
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
    pub(super) async fn seed_cold(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        cancel: CancellationToken,
    ) -> Result<Option<(WebWrite, u64)>, WebStop> {
        self.restore(profile).await;
        let Some((_, identity)) = self.account(profile).identity.usable() else {
            return Ok(None);
        };
        log::info!(target: "app_core::school_session", "writing the saved identity into a cold view profile={profile:?} identity={identity}");
        let write = self.seed(profile, identity, cancel, |sessions, profile, identity| {
            let (snapshot, current) = sessions.account(profile).identity.usable()?;
            (current == identity).then_some(snapshot)
        })?;
        Ok(Some((write, identity)))
    }

    /// A cold view landed on the identity provider's sign-in page with
    /// identity `generation` written: it is no identity any more.
    #[cfg(feature = "web-cookie-records")]
    pub(super) async fn cold_refused(&self, profile: SchoolAuthProfile, generation: u64) {
        let account = self.account(profile);
        log::info!(target: "app_core::school_session", "the web refused the written identity profile={profile:?} generation={generation}");
        account.identity.invalidate(generation);
        self.changed();
        self.publish();
        self.persist(profile, account.owner.generation()).await;
    }
}

#[cfg(all(test, feature = "web-cookie-records"))]
#[path = "../tests/school_session__exchange.rs"]
mod tests;
