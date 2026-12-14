//! An account's session as the device keeps it: the identity, Core's site
//! instances, the web view's site session (`web-cookie-records`) and the hold
//! on its sign-ins, in one device-only vault item per account
//! (`school-session-science`, `school-session-tokyo-tech`), spread over
//! several items where one is too small for it (`secret_parts`). Never
//! synchronized; the account barrier deletes it. Cookies read back are only
//! a candidate: the first request finds out whether the school still
//! honours them.

use super::{
    hold::{Failures, Hold},
    jar::Jar,
    Inner, Snapshot, WebCookie,
};
use crate::school_auth::SchoolAuthProfile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// An item of another version is not read: the next sign-in replaces it.
const VERSION: u8 = 4;

#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    version: u8,
    identity: Option<SavedIdentity>,
    /// Core's site instances, each jar as `jar::Jar::save` wrote it.
    sites: BTreeMap<String, String>,
    /// The web view's site session: the account's other school cookies.
    #[cfg(feature = "web-cookie-records")]
    web_site: Vec<WebCookie>,
    /// Kept so a relaunch does not reset it (`d/wkdrtx`).
    hold: Option<Hold>,
    failures: Failures,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedIdentity {
    cookies: Vec<WebCookie>,
    /// The school sent it to the sign-in page: no view and no SSO gets it.
    invalid: bool,
}

impl Saved {
    fn decode(text: &str) -> Option<Self> {
        serde_json::from_str::<Self>(text)
            .ok()
            .filter(|saved| saved.version == VERSION)
    }
}

impl Inner {
    /// Reads the account's vault items once: its session and the refusals
    /// kept on this device. The read holds a permit until what it read is
    /// installed, so a barrier forgets and deletes only after it; the
    /// blocking read holds one of its own to its end, since a shell's vault
    /// is free to write while it reads.
    pub(super) async fn restore(&self, profile: SchoolAuthProfile) {
        let account = self.account(profile);
        let mut first = false;
        account
            .restored
            .get_or_init(|| async {
                first = true;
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
                account.identity.restore_limits(saved.hold, saved.failures);
                #[cfg(feature = "web-cookie-records")]
                {
                    *super::guard(&account.web_site) = saved.web_site;
                }
                if let Some(identity) = saved.identity {
                    let snapshot = Snapshot {
                        cookies: identity.cookies,
                    };
                    let Some(generation) = account.identity.restore(snapshot, identity.invalid)
                    else {
                        return;
                    };
                    for site in &account.sites {
                        let jar = saved.sites.get(site.site.key());
                        if let Some(jar) = jar.and_then(|jar| Jar::load(jar)) {
                            site.install_restored(jar, generation);
                        }
                    }
                }
                log::info!(target: "app_core::school_session", "restored the saved session profile={profile:?}");
            })
            .await;
        // The jars and refusals are known now, no longer unchecked.
        if first {
            self.changed();
        }
        self.publish();
    }

    /// The account's session as it stands; `None` when there is nothing to
    /// keep.
    fn session(&self, profile: SchoolAuthProfile) -> Option<Saved> {
        let account = self.account(profile);
        let (hold, failures) = account.identity.limits();
        let saved = Saved {
            version: VERSION,
            identity: account
                .identity
                .persisted()
                .map(|(snapshot, invalid)| SavedIdentity {
                    cookies: snapshot.cookies.clone(),
                    invalid,
                }),
            sites: account
                .sites
                .iter()
                .filter_map(|site| Some((site.site.key().to_owned(), site.saved_jar()?)))
                .collect(),
            #[cfg(feature = "web-cookie-records")]
            web_site: super::guard(&account.web_site).clone(),
            hold,
            failures,
        };
        let empty = Saved {
            version: VERSION,
            ..Saved::default()
        };
        (saved != empty).then_some(saved)
    }

    /// Saves the account's session, for an operation of account generation
    /// `generation`. The write holds a permit of that generation until it
    /// lands, however the caller ends: a barrier waits for it, so it never
    /// lands after the barrier deleted the item, and an operation of an
    /// older generation writes nothing. The account's writes go one after
    /// another, each with the session as it stands at its turn, so an older
    /// one never lands over a newer.
    pub(super) async fn persist(&self, profile: SchoolAuthProfile, generation: u64) {
        let account = self.account(profile);
        let turn = account.saving.clone().lock_owned().await;
        let Some(permit) = account.owner.permit_of(generation) else {
            return;
        };
        let Some(text) = self
            .session(profile)
            .and_then(|saved| serde_json::to_string(&saved).ok())
        else {
            return;
        };
        let auth = self.auth.clone();
        let stored = tokio::task::spawn_blocking(move || {
            let (_permit, _turn) = (permit, turn);
            auth.store_session(profile, &text)
        })
        .await;
        if let Ok(Err(error)) = stored {
            log::warn!(target: "app_core::school_session", "session not saved profile={profile:?}: {error}");
        }
    }
}
