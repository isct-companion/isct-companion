//! What Core and the web view give each other where Core keeps the web's
//! cookies (`web-cookie-records`: macOS, Windows and iOS, whose engines keep
//! session cookies in memory only; Android's `CookieManager` keeps them
//! itself, so there Core only writes the identity).
//!
//! The app has one user: the saved account and the one signed in by hand on
//! a school page are the same person's, so an account has one identity, the
//! one the school accepted last, whoever brought it.
//!
//! Web → Core: when a school page lands signed in after a hop through the
//! identity provider, and when the app goes to the background, the shell's
//! school cookies are read back (`WebCookieSeed::read`), stamped with the
//! account generation they were asked in: one a barrier moved past is
//! dropped. All views of an account share the identity provider's one
//! session cookie (Extic's `_exgen_idp_session` keeps its name before the
//! password, after it and once signed in), so what a view in the middle of a
//! sign-in holds is no session (`p4jdj5`): an identity is taken only when a
//! page just landed signed in, and site cookies only from the views on a
//! signed-in school page, merged by cookie. Core's own site instances never
//! take the web's site cookies.
//!
//! Core → web: a cold web view (no view of the account opened a page in this
//! process) gets the web's site session and the identity, unless the school
//! found it invalid, before its first page and without a verification
//! (`seed_cold`). Site cookies go into a cold view only: in one already in
//! use they would replace the session a half-filled form belongs to.

use super::{
    cookies::{self, same_identity, WebCookieRead},
    guard, Inner, Snapshot, WebCookie, WebStop, WebWrite, WEB_STORE_LIMIT,
};
use crate::school_auth::SchoolAuthProfile;
use std::sync::{Arc, Weak};
use tokio_util::sync::CancellationToken;

/// Why an account's web cookies are read back, and from which pages.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Harvest {
    /// A page of the account just landed signed in after the identity
    /// provider: the school accepted the identity the store holds now. When
    /// false (the app went to the background), no identity is taken.
    pub(crate) landed: bool,
    /// The pages of the account's views that are on a signed-in school page
    /// now: only the site cookies one of them gets are taken.
    pub(crate) pages: Vec<url::Url>,
}

/// A cold view's write, and the generation of the identity in it; `None`
/// for the site session alone.
pub(crate) struct ColdWrite {
    pub(crate) write: WebWrite,
    pub(crate) identity: Option<u64>,
}

impl Inner {
    /// Reads the web's school cookies once and takes them into the records
    /// of each account asked, in the account generation it has now.
    pub(super) async fn harvest(self: &Arc<Self>, asked: Vec<(SchoolAuthProfile, Harvest)>) {
        if !self.web.attached() || asked.is_empty() {
            return;
        }
        let asked: Vec<(SchoolAuthProfile, u64, Harvest)> = asked
            .into_iter()
            .map(|(profile, why)| (profile, self.account(profile).owner.generation(), why))
            .collect();
        let wait = self.web.read(&self.tasks);
        let reads = match tokio::time::timeout(WEB_STORE_LIMIT, wait).await {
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
        for (profile, generation, why) in asked {
            self.take_web(profile, generation, &cookies, &why).await;
        }
    }

    /// Takes the web's `cookies` into `profile`'s records for account
    /// generation `generation`, and saves them when anything changed.
    pub(super) async fn take_web(
        &self,
        profile: SchoolAuthProfile,
        generation: u64,
        cookies: &[WebCookie],
        why: &Harvest,
    ) {
        let account = self.account(profile);
        let Some(permit) = account.owner.permit_of(generation) else {
            log::info!(target: "app_core::school_session", "web cookies of an ended account generation dropped profile={profile:?}");
            return;
        };
        self.restore(profile).await;
        let split = cookies::split(profile, cookies);
        let mut changed = {
            let mut site = guard(&account.web_site);
            let merged = cookies::merge_site(&site, &split.site, &why.pages);
            let changed = merged != *site;
            *site = merged;
            changed
        };
        if why.landed && !split.identity.is_empty() {
            let held = account.identity.current();
            match held {
                // The web holds Core's identity: the landing confirms it.
                Some((shared, held)) if same_identity(&shared.cookies, &split.identity) => {
                    changed |= account.identity.confirm(held);
                }
                _ => {
                    let adopted = account.identity.adopt(Snapshot {
                        cookies: split.identity,
                    });
                    log::info!(target: "app_core::school_session", "the web signed in; its identity is the account's profile={profile:?} generation={adopted}");
                    changed = true;
                }
            }
            self.changed();
            self.publish();
        }
        drop(permit);
        if changed {
            self.persist(profile, generation).await;
        }
    }

    /// Writes into a cold web view the web's site session and the identity,
    /// unless the school found it invalid, unverified; `None` when there is
    /// nothing to write.
    pub(super) async fn seed_cold(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        cancel: CancellationToken,
    ) -> Result<Option<ColdWrite>, WebStop> {
        if !self.web.attached() {
            return Err(WebStop::Unsupported);
        }
        self.restore(profile).await;
        let account = self.account(profile);
        let Some(permit) = account.owner.permit() else {
            return Err(WebStop::Stale);
        };
        let mut cookies = guard(&account.web_site).clone();
        let identity = account.identity.usable().map(|(snapshot, generation)| {
            cookies.extend(snapshot.cookies.iter().cloned());
            generation
        });
        if cookies.is_empty() {
            return Ok(None);
        }
        if !self.web.usable() {
            return Err(WebStop::Storage);
        }
        log::info!(target: "app_core::school_session", "writing the saved web session into a cold view profile={profile:?} identity={identity:?} cookies={}", cookies.len());
        let sessions: Weak<Self> = Arc::downgrade(self);
        let account_generation = permit.generation();
        let valid = Box::new(move || {
            !cancel.is_cancelled()
                && sessions.upgrade().is_some_and(|sessions| {
                    let account = sessions.account(profile);
                    account.owner.generation() == account_generation
                        && identity.is_none_or(|identity| {
                            account
                                .identity
                                .usable()
                                .is_some_and(|(_, current)| current == identity)
                        })
                })
        });
        Ok(Some(ColdWrite {
            write: WebWrite {
                wait: self.web.write(&self.tasks, profile, cookies, valid),
                answer: None,
            },
            identity,
        }))
    }

    /// A cold view landed on the identity provider's sign-in page with
    /// identity `generation` written: it is no identity any more.
    pub(super) async fn cold_refused(&self, profile: SchoolAuthProfile, generation: u64) {
        let account = self.account(profile);
        log::info!(target: "app_core::school_session", "the web refused the written identity profile={profile:?} generation={generation}");
        account.identity.invalidate(generation);
        self.changed();
        self.publish();
        self.persist(profile, account.owner.generation()).await;
    }
}

#[cfg(test)]
#[path = "../tests/school_session__exchange.rs"]
mod tests;
