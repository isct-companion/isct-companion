//! What the cookie manager exchanges with the web view.
//!
//! Web → Core: when a school page lands signed in after a hop through the
//! identity provider, and when the app goes to the background, the shell's
//! school cookies are read back (`WebCookieSeed::read`) and taken into each
//! account's records, stamped with the account generation they were asked
//! in: one a barrier moved past is dropped. The web's site sessions are
//! always kept, for the web. An identity with the shared one's values only
//! confirms it. Another identity reaches Core's reads only when the account
//! is configured and the page it signs in to names the saved account
//! (`site::check_account`, by fingerprint); otherwise it is the web's own.
//!
//! Core → web: a cold web view (no view of the account opened in this
//! process) gets the web's site session and the latest identity the school
//! has not found invalid before its first page, without a verification
//! (`seed_cold`). A shared identity is written only while the account is
//! usable; the web's own cookies are the web's, written whatever Core's
//! account says, except during a sign-out.

use super::{
    cookies::{
        self, choose, same_identity, Chosen, IdentityBody, Origin, Record, RecordState, Shell,
    },
    guard,
    site::Account,
    Inner, Snapshot, WebCookie, WebStop, WebWrite, VERIFY_DEADLINE, WEB_STORE_LIMIT,
};
use crate::school_auth::SchoolAuthProfile;
use std::sync::{Arc, Weak};
use tokio_util::sync::CancellationToken;

/// Why the web's cookies are read back.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Harvest {
    /// A page landed signed in after the identity provider: the school
    /// accepted what the store holds now.
    Landed,
    /// The app went to the background: what the store holds, unconfirmed.
    Away,
}

/// What a cold write put into the web view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ColdWrite {
    /// The shared identity of this generation, not verified lately.
    Shared(u64),
    /// The shared identity of this generation, verified less than
    /// `VERIFIED_FRESH` ago: a refusal of it is handled as a warm view's.
    Verified(u64),
    /// The web's own identity.
    Web,
    /// Only the web's site session.
    SiteOnly,
}

impl Inner {
    /// Reads the web's school cookies once and takes them into the records
    /// of `profiles`, each in the account generation it has now.
    pub(super) async fn harvest(self: &Arc<Self>, profiles: &[SchoolAuthProfile], why: Harvest) {
        if !self.web.attached() || profiles.is_empty() {
            return;
        }
        let asked: Vec<(SchoolAuthProfile, u64)> = profiles
            .iter()
            .map(|profile| (*profile, self.account(*profile).owner.generation()))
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
        let cookies = cookies::complete(reads);
        for (profile, generation) in asked {
            self.take_web(profile, generation, &cookies, why).await;
        }
    }

    /// Takes the web's `cookies` into `profile`'s records for account
    /// generation `generation`, and saves them when anything changed.
    pub(super) async fn take_web(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        generation: u64,
        cookies: &[WebCookie],
        why: Harvest,
    ) {
        let account = self.account(profile);
        let Some(permit) = account.owner.permit_of(generation) else {
            log::info!(target: "app_core::school_session", "web cookies of an ended account generation dropped profile={profile:?}");
            return;
        };
        if account.owner.sign_out_pending() {
            return;
        }
        self.restore(profile).await;
        let split = cookies::split(profile, cookies);
        let state = match why {
            Harvest::Landed => RecordState::confirmed_now(),
            Harvest::Away => RecordState::Unconfirmed,
        };
        let mut changed = false;
        if !split.site.is_empty() {
            let mut web = guard(&account.web);
            let same = web
                .site
                .as_ref()
                .is_some_and(|record| record.body == split.site);
            if !same || why == Harvest::Landed {
                web.site = Some(Record::new(
                    Origin::here(Shell::Web),
                    generation,
                    state,
                    split.site,
                ));
                changed = true;
            }
        }
        if !split.identity.is_empty() {
            changed |= self
                .take_web_identity(profile, generation, split.identity, why, &permit)
                .await;
        }
        drop(permit);
        if changed {
            self.persist(profile, generation).await;
        }
    }

    /// The identity part of `take_web`; whether a record changed.
    async fn take_web_identity(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        generation: u64,
        offered: Vec<WebCookie>,
        why: Harvest,
        permit: &super::Permit,
    ) -> bool {
        let account = self.account(profile);
        if let Some((shared, shared_generation)) = account.identity.current() {
            if same_identity(&shared.cookies, &offered) {
                // The web holds Core's identity: a landing confirms it.
                if why == Harvest::Landed && account.identity.confirm(shared_generation) {
                    self.changed();
                    self.publish();
                }
                return false;
            }
        }
        {
            let mut web = guard(&account.web);
            if let Some(record) = web.identity.as_ref() {
                if same_identity(&record.body.cookies, &offered) {
                    if why == Harvest::Landed {
                        web.identity = Some(record.with_state(RecordState::confirmed_now()));
                        return true;
                    }
                    return false;
                }
            }
        }
        // A new identity. Only one a page just accepted is checked; one read
        // on the way to the background is kept for the web as it is.
        let snapshot = Snapshot {
            cookies: offered.clone(),
            shell: Shell::Web,
            ..Snapshot::default()
        };
        let checked = match why {
            Harvest::Landed if account.identity.configured() => {
                self.account_check(profile, &snapshot, permit).await
            }
            _ => None,
        };
        match checked {
            Some((Account::Saved(fresh), fingerprint)) => {
                let generation = account.identity.adopt(Snapshot {
                    shell: Shell::Web,
                    account: Some(fingerprint),
                    ..fresh
                });
                guard(&account.web).identity = None;
                log::info!(target: "app_core::school_session", "the web's identity is the saved account's; shared profile={profile:?} generation={generation}");
                self.changed();
                self.publish();
            }
            Some((Account::SignedOut, _)) => {
                log::info!(target: "app_core::school_session", "the web's identity was already signed out profile={profile:?}");
                return false;
            }
            other => {
                if matches!(other, Some((Account::Other, _))) {
                    log::info!(target: "app_core::school_session", "the web's identity is another account's; kept for the web profile={profile:?}");
                }
                guard(&account.web).identity = Some(Record::new(
                    Origin::here(Shell::Web),
                    generation,
                    match why {
                        Harvest::Landed => RecordState::confirmed_now(),
                        Harvest::Away => RecordState::Unconfirmed,
                    },
                    IdentityBody {
                        cookies: offered,
                        account: None,
                    },
                ));
            }
        }
        true
    }

    /// The account check of `snapshot` against the saved account, within
    /// `VERIFY_DEADLINE` and the permit's barrier; with the saved account's
    /// fingerprint. `None` when it could not run.
    async fn account_check(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        snapshot: &Snapshot,
        permit: &super::Permit,
    ) -> Option<(Account, String)> {
        if self.is_offline() {
            return None;
        }
        let blocking = self.account(profile).owner.permit_of(permit.generation())?;
        let auth = self.auth.clone();
        let read = tokio::task::spawn_blocking(move || {
            let _permit = blocking;
            let key = auth.device_key().ok()?;
            let saved = auth.load(profile).ok().flatten()?;
            Some((key, saved.username))
        })
        .await
        .ok()
        .flatten();
        let Some((key, saved)) = read else {
            log::warn!(target: "app_core::school_session", "account check skipped: the device key or the saved account could not be read");
            return None;
        };
        let cancel = permit.cancel().clone();
        let checked = tokio::select! {
            biased;
            _ = cancel.cancelled() => None,
            checked = tokio::time::timeout(
                VERIFY_DEADLINE,
                self.check_account(profile, snapshot, &key, &saved),
            ) => checked.ok(),
        }?;
        Some((checked, cookies::fingerprint(&key, &saved)))
    }

    /// Writes into a cold web view the web's site session and the latest
    /// identity the school has not found invalid, unverified; `None` when
    /// there is nothing to write.
    pub(super) async fn seed_cold(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        cancel: CancellationToken,
    ) -> Result<Option<(WebWrite, ColdWrite)>, WebStop> {
        if !self.web.attached() {
            return Err(WebStop::Unsupported);
        }
        self.restore(profile).await;
        let account = self.account(profile);
        let Some(permit) = account.owner.permit() else {
            return Err(WebStop::Stale);
        };
        if account.owner.sign_out_pending() {
            return Err(WebStop::Stale);
        }
        let shared = account.identity.shared().filter(|_| self.usable(profile));
        let (site, chosen, web_identity) = {
            let web = guard(&account.web);
            let site = web
                .site
                .as_ref()
                .filter(|record| record.state != RecordState::Invalid)
                .map(|record| record.body.clone())
                .unwrap_or_default();
            let chosen = choose(shared, web.identity.as_ref().map(|record| record.state));
            let web_identity = web
                .identity
                .as_ref()
                .map(|record| record.body.cookies.clone());
            (site, chosen, web_identity)
        };
        let (identity, written) = match chosen {
            Some(Chosen::Shared(generation)) => match account.identity.latest(generation) {
                Some(snapshot) if account.identity.fresh() == Some(generation) => {
                    (snapshot.cookies.clone(), ColdWrite::Verified(generation))
                }
                Some(snapshot) => (snapshot.cookies.clone(), ColdWrite::Shared(generation)),
                None => (Vec::new(), ColdWrite::SiteOnly),
            },
            Some(Chosen::Web) => (web_identity.unwrap_or_default(), ColdWrite::Web),
            None => (Vec::new(), ColdWrite::SiteOnly),
        };
        if identity.is_empty() && site.is_empty() {
            return Ok(None);
        }
        if !self.web.usable() {
            return Err(WebStop::Storage);
        }
        let mut cookies = site;
        cookies.extend(identity);
        log::info!(target: "app_core::school_session", "writing the saved web session into a cold view profile={profile:?} {written:?} cookies={}", cookies.len());
        let sessions: Weak<Self> = Arc::downgrade(self);
        let account_generation = permit.generation();
        drop(permit);
        let valid = Box::new(move || {
            !cancel.is_cancelled()
                && sessions.upgrade().is_some_and(|sessions| {
                    let account = sessions.account(profile);
                    account.owner.generation() == account_generation
                        && !account.owner.sign_out_pending()
                        && match written {
                            ColdWrite::Shared(generation) | ColdWrite::Verified(generation) => {
                                account.identity.latest(generation).is_some()
                            }
                            ColdWrite::Web | ColdWrite::SiteOnly => true,
                        }
                })
        });
        Ok(Some((
            WebWrite {
                wait: self.web.write(&self.tasks, profile, cookies, valid),
                answer: None,
            },
            written,
        )))
    }

    /// A cold write's view landed on the identity provider's sign-in page:
    /// the identity it wrote is no identity any more.
    pub(super) async fn cold_refused(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        written: ColdWrite,
    ) {
        let account = self.account(profile);
        match written {
            ColdWrite::Shared(generation) => {
                log::info!(target: "app_core::school_session", "the web refused the written identity profile={profile:?} generation={generation}");
                account.identity.invalidate(generation);
            }
            ColdWrite::Web => {
                let mut web = guard(&account.web);
                if let Some(record) = web.identity.as_ref() {
                    web.identity = Some(record.with_state(RecordState::Invalid));
                }
            }
            // A verified identity refused at once goes the warm way: written
            // again and, refused again, a sign-in (`operation::operate`).
            ColdWrite::Verified(_) | ColdWrite::SiteOnly => return,
        }
        self.changed();
        self.publish();
        self.persist(profile, account.owner.generation()).await;
    }
}
