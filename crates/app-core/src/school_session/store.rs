//! An account's cookies as the device keeps them: the cookie manager's
//! records (`cookies`) in one device-only vault item per account
//! (`school-session-science`, `school-session-tokyo-tech`), spread over
//! several items where one is too small for it (`secret_parts`). Never
//! synchronized; the account barrier deletes it. A record read back is only
//! a candidate: the first request finds out whether the school still
//! honours it.

use super::{
    cookies::{intact, IdentityBody, Origin, Record, RecordState, Shell},
    cooldown::{Cooldown, Failures},
    jar::Jar,
    Inner, Site, Snapshot, WebCookie,
};
use crate::school_auth::SchoolAuthProfile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

const VERSION: u8 = 3;

/// The account's records.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Saved {
    version: u8,
    /// The identity Core and the web share.
    pub(super) identity: Option<Record<IdentityBody>>,
    /// The web's own identity, not matched to the saved account.
    pub(super) web_identity: Option<Record<IdentityBody>>,
    /// Core's site instances, each jar as `jar::Jar::save` wrote it.
    pub(super) sites: BTreeMap<String, Record<String>>,
    /// The web view's site sessions: the account's other school cookies.
    pub(super) web_site: Option<Record<Vec<WebCookie>>>,
    /// The cooldown no action lifts, so a relaunch keeps it (`d/wkdrtx`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) cooldown: Option<Cooldown>,
    /// Recent sign-ins that submitted credentials and failed.
    #[serde(default, skip_serializing_if = "Failures::is_empty")]
    pub(super) failures: Failures,
}

impl Saved {
    pub(super) fn new() -> Self {
        Self {
            version: VERSION,
            ..Self::default()
        }
    }

    pub(super) fn encode(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// The records of this build's version, each one whole: a corrupt
    /// record (its CRC does not match) is dropped, the others are kept. An
    /// item of another version is not read: the next sign-in replaces it.
    pub(super) fn decode(text: &str) -> Option<Self> {
        let saved = serde_json::from_str::<Self>(text)
            .ok()
            .filter(|saved| saved.version == VERSION)?;
        Some(Self {
            version: VERSION,
            identity: intact(saved.identity, "identity"),
            web_identity: intact(saved.web_identity, "web identity"),
            sites: saved
                .sites
                .into_iter()
                .filter_map(|(key, record)| Some((key, intact(Some(record), "site")?)))
                .collect(),
            web_site: intact(saved.web_site, "web site session"),
            cooldown: saved.cooldown,
            failures: saved.failures,
        })
    }

    /// Every record as a restart reads it back in account generation
    /// `account`: unconfirmed, a known invalid identity still invalid.
    pub(super) fn restored(&self, account: u64) -> Self {
        Self {
            version: VERSION,
            identity: self
                .identity
                .as_ref()
                .map(|record| record.restored(account)),
            web_identity: self
                .web_identity
                .as_ref()
                .map(|record| record.restored(account)),
            sites: self
                .sites
                .iter()
                .map(|(key, record)| (key.clone(), record.restored(account)))
                .collect(),
            web_site: self
                .web_site
                .as_ref()
                .map(|record| record.restored(account)),
            cooldown: self.cooldown,
            failures: self.failures.clone(),
        }
    }

    pub(super) fn site(&self, site: Site) -> Option<&str> {
        self.sites
            .get(site.key())
            .map(|record| record.body.as_str())
    }
}

/// The web's side of an account in the cookie manager: its own identity
/// (one the account check did not give the background) and its site
/// sessions. Core never reads with either.
#[derive(Default)]
pub(super) struct WebSide {
    pub(super) identity: Option<Record<IdentityBody>>,
    pub(super) site: Option<Record<Vec<WebCookie>>>,
}

impl WebSide {
    pub(super) fn forget(&mut self) {
        self.identity = None;
        self.site = None;
    }
}

impl Inner {
    /// Reads the account's vault items once: its records and the refusals
    /// kept on this device. The read holds a permit until what it read is
    /// installed, so a barrier forgets and deletes only after it; the
    /// blocking read holds one of its own to its end, since a shell's vault
    /// is free to write while it reads.
    pub(super) async fn restore(&self, profile: SchoolAuthProfile) {
        let account = self.account(profile);
        let first = AtomicBool::new(false);
        account
            .restored
            .get_or_init(|| async {
                first.store(true, Ordering::SeqCst);
                // A barrier is running: it deletes the item anyway.
                let Some(permit) = account.owner.permit() else {
                    return;
                };
                let Some(blocking) = account.owner.permit_of(permit.generation()) else {
                    return;
                };
                let auth = self.auth.clone();
                let loaded = tokio::task::spawn_blocking(move || {
                    let _permit = blocking;
                    if let Err(error) = auth.load_refusals() {
                        log::warn!(target: "app_core::school_session", "refusals not read: {error}");
                    }
                    let saved = auth.load_session(profile).ok().flatten()?;
                    Saved::decode(&saved)
                })
                .await
                .ok()
                .flatten();
                let Some(saved) = loaded else { return };
                let saved = saved.restored(permit.generation());
                account
                    .identity
                    .restore_limits(saved.cooldown, saved.failures.clone());
                {
                    let mut web = super::guard(&account.web);
                    web.identity = web.identity.take().or(saved.web_identity.clone());
                    web.site = web.site.take().or(saved.web_site.clone());
                }
                let Some(record) = saved.identity.as_ref() else {
                    log::info!(target: "app_core::school_session", "restored the web's saved cookies profile={profile:?}");
                    return;
                };
                let snapshot = Snapshot {
                    cookies: record.body.cookies.clone(),
                    ..Snapshot::default()
                };
                let invalid = record.state == RecordState::Invalid;
                let Some(generation) = account.identity.restore(snapshot, invalid) else {
                    return;
                };
                for site in &account.sites {
                    if let Some(jar) = saved.site(site.site).and_then(Jar::load) {
                        site.install_restored(jar, generation);
                    }
                }
                log::info!(target: "app_core::school_session", "restored the saved session profile={profile:?}");
            })
            .await;
        // The jars and refusals are known now, no longer unchecked.
        if first.load(Ordering::SeqCst) {
            self.changed();
        }
        self.publish();
    }

    /// The account's records as they stand, for account generation
    /// `generation`.
    pub(super) fn records(&self, profile: SchoolAuthProfile, generation: u64) -> Saved {
        let account = self.account(profile);
        let mut saved = Saved::new();
        if let Some((snapshot, state, origin)) = account.identity.persisted() {
            saved.identity = Some(Record::new(
                origin,
                generation,
                state,
                IdentityBody {
                    cookies: snapshot.cookies.clone(),
                    account: snapshot.account.clone(),
                },
            ));
        }
        for site in &account.sites {
            if let Some((jar, state)) = site.saved_jar() {
                saved.sites.insert(
                    site.site.key().to_owned(),
                    Record::new(Origin::here(Shell::Core), generation, state, jar),
                );
            }
        }
        let web = super::guard(&account.web);
        saved.web_identity = web.identity.clone();
        saved.web_site = web.site.clone();
        (saved.cooldown, saved.failures) = account.identity.limits();
        saved
    }

    /// Saves the account's records, for an operation of account generation
    /// `generation`. The write holds a permit of that generation until it
    /// lands, however the caller ends: a barrier waits for it, so it never
    /// lands after the barrier deleted the item, and an operation of an
    /// older generation writes nothing.
    pub(super) async fn persist(&self, profile: SchoolAuthProfile, generation: u64) {
        let account = self.account(profile);
        let Some(permit) = account.owner.permit_of(generation) else {
            return;
        };
        let saved = self.records(profile, generation);
        if saved.identity.is_none()
            && saved.web_identity.is_none()
            && saved.web_site.is_none()
            && saved.cooldown.is_none()
            && saved.failures.is_empty()
        {
            return;
        }
        let Some(text) = saved.encode() else { return };
        let auth = self.auth.clone();
        let stored = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            auth.store_session(profile, &text)
        })
        .await;
        if let Ok(Err(error)) = stored {
            log::warn!(target: "app_core::school_session", "session not saved profile={profile:?}: {error}");
        }
    }
}
