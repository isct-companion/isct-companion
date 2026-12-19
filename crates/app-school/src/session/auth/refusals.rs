//! What the school refused: each account's refusal of one exact credentials
//! value, kept on this device until those credentials change or are accepted.

use super::{
    credentials::digest, Accounts, SchoolAuthError, SchoolAuthProfile, SchoolAuthService,
    SchoolCredentials,
};
use crate::session::SchoolSignInProblem;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Device-local: the school's refusal of one exact credentials value, kept
/// so a relaunch never sends a refused password again. Never synchronized:
/// another device hears it from the school itself.
pub(super) const SCHOOL_REFUSAL_ACCOUNT: &str = "school-refusals";

const REFUSAL_VERSION: u8 = 1;

#[derive(Default, Deserialize, Serialize)]
struct RefusalBundle {
    version: u8,
    accounts: HashMap<SchoolAuthProfile, Refusal>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Refusal {
    /// `digest` of the credentials the school refused; other credentials
    /// (changed here or on another device) are not refused.
    pub(super) credentials: String,
    pub(super) problem: SchoolSignInProblem,
    /// It came after an acceptance whose marker could not be removed: the
    /// marker says nothing about this refusal, and a relaunch keeps it. Only
    /// an acceptance that rewrites the record ends it then, so a marker stuck
    /// twice holds accepted credentials back until the next Retry: never the
    /// other way round, sending a refused password again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    after_marker: bool,
}

impl Accounts {
    pub(super) fn refusals(&self) -> HashMap<SchoolAuthProfile, Refusal> {
        self.refusals.clone().unwrap_or_default()
    }

    /// The refusal of the verified credentials, if one is kept.
    pub(super) fn refusal(&self, profile: SchoolAuthProfile) -> Option<&Refusal> {
        let verified = self.verified.get(&profile)?;
        self.refusals
            .as_ref()?
            .get(&profile)
            .filter(|refusal| refusal.credentials == digest(verified))
    }
}

impl SchoolAuthService {
    /// The school turned `credentials` down, or wants the person on its
    /// page: kept with exactly these credentials across launches, while they
    /// are the verified ones. Returns whether they are the verified ones. The
    /// refusal holds them back in memory first, under the same lock, and
    /// then goes to the vault: an `Err` is a refusal held in this process
    /// that the vault did not keep (a relaunch may not know it).
    pub fn record_refusal(
        &self,
        profile: SchoolAuthProfile,
        credentials: &SchoolCredentials,
        problem: &SchoolSignInProblem,
    ) -> Result<bool, SchoolAuthError> {
        let mut accounts = self.lock()?;
        self.unlock_accounts(&mut accounts)?;
        if accounts.verified.get(&profile) != Some(credentials) {
            return Ok(false);
        }
        let mut refusals = accounts.refusals();
        let mut refusal = Refusal {
            credentials: digest(credentials),
            problem: problem.clone(),
            after_marker: false,
        };
        refusals.insert(profile, refusal.clone());
        accounts.refusals = Some(refusals.clone());
        accounts.unsaved_refusals.insert(profile);
        self.note(&accounts);
        // An acceptance marker left by an earlier acceptance would lift the
        // refusal at the next launch. One that cannot be removed (or read)
        // goes on record with it, so it lifts nothing.
        let key = profile.acceptance_key();
        if self.marker(key).unwrap_or(true) {
            if let Err(error) = self.set_marker(key, false) {
                log::warn!(target: "app_school::session", "an old acceptance marker was not removed: {error}");
                refusal.after_marker = true;
                refusals.insert(profile, refusal);
                accounts.refusals = Some(refusals.clone());
            }
        }
        // The whole record: once it lands, every refusal in it is kept.
        self.write_refusals(&refusals)?;
        accounts.unsaved_refusals.clear();
        self.note(&accounts);
        Ok(true)
    }

    /// The school accepted `credentials` without a Connect (a sign-in on its
    /// own, a Retry): a refusal kept for exactly them goes.
    pub(crate) fn clear_refusal(
        &self,
        profile: SchoolAuthProfile,
        credentials: &SchoolCredentials,
    ) -> Result<(), SchoolAuthError> {
        let mut accounts = self.lock()?;
        self.unlock_accounts(&mut accounts)?;
        let refusals = accounts.refusals();
        if refusals
            .get(&profile)
            .is_none_or(|refusal| refusal.credentials != digest(credentials))
        {
            return Ok(());
        }
        self.accepted(&mut accounts, profile)
    }

    /// The person got past the page the school stopped at after accepting
    /// the credentials: that refusal goes.
    pub(crate) fn lift_refusal(&self, profile: SchoolAuthProfile) -> Result<(), SchoolAuthError> {
        self.accepted(&mut *self.lock()?, profile)
    }

    /// The refusal of the profile's credentials, as the vault was last read.
    /// Never touches the vault.
    pub(crate) fn refusal(&self, profile: SchoolAuthProfile) -> Option<SchoolSignInProblem> {
        self.shown
            .lock()
            .ok()?
            .get(&profile)
            .map(|(problem, _)| problem.clone())
    }

    pub(crate) fn refusal_unsaved(&self, profile: SchoolAuthProfile) -> bool {
        self.shown
            .lock()
            .ok()
            .and_then(|shown| shown.get(&profile).map(|(_, unsaved)| *unsaved))
            .unwrap_or(false)
    }

    /// Reads the device-local refusals, without the synchronized item.
    pub fn load_refusals(&self) -> Result<(), SchoolAuthError> {
        let mut accounts = self.lock()?;
        self.read_refusals(&mut accounts)?;
        self.note(&accounts);
        Ok(())
    }

    /// Keeps the refusals `refusal` shows in step with `accounts`: checked
    /// against the verified credentials once those were read, as recorded
    /// before that.
    pub(super) fn note(&self, accounts: &Accounts) {
        let shown = [SchoolAuthProfile::Science, SchoolAuthProfile::TokyoTech]
            .into_iter()
            .filter_map(|profile| {
                let refusal = if accounts.payload.is_some() {
                    accounts.refusal(profile)
                } else {
                    accounts.refusals.as_ref()?.get(&profile)
                };
                Some((
                    profile,
                    (
                        refusal?.problem.clone(),
                        accounts.unsaved_refusals.contains(&profile),
                    ),
                ))
            })
            .collect();
        if let Ok(mut current) = self.shown.lock() {
            *current = shown;
        }
    }

    /// The matching credentials were accepted. If the refusal item cannot
    /// be updated, persist the acceptance before reporting success.
    pub(super) fn accepted(
        &self,
        accounts: &mut Accounts,
        profile: SchoolAuthProfile,
    ) -> Result<(), SchoolAuthError> {
        let mut remaining = accounts.refusals();
        if remaining.remove(&profile).is_some() {
            if self.write_refusals(&remaining).is_err() {
                self.set_marker(profile.acceptance_key(), true)?;
                accounts.unsaved_refusals.remove(&profile);
            } else {
                accounts.unsaved_refusals.clear();
            }
            accounts.refusals = Some(remaining);
        }
        self.note(accounts);
        Ok(())
    }

    /// Keeps `refusals`, fewer than before, in memory at once and writes
    /// them. A failed write overturns nothing already saved and holds no
    /// credentials back: what is left on disk is about other credentials,
    /// or rewritten whole by the next write of the refusals (an accepted
    /// Retry included).
    pub(super) fn drop_refusals(
        &self,
        accounts: &mut Accounts,
        refusals: HashMap<SchoolAuthProfile, Refusal>,
    ) {
        if let Err(error) = self.write_refusals(&refusals) {
            log::warn!(target: "app_school::session", "a refusal that no longer applies was not deleted: {error}");
        } else {
            accounts.unsaved_refusals.clear();
        }
        accounts
            .unsaved_refusals
            .retain(|profile| refusals.contains_key(profile));
        accounts.refusals = Some(refusals);
    }

    pub(super) fn read_refusals(&self, accounts: &mut Accounts) -> Result<(), SchoolAuthError> {
        if accounts.refusals.is_some() {
            return Ok(());
        }
        // A record of another version is not read: the next refusal
        // replaces it.
        let refusals = match self.vault.load(SCHOOL_REFUSAL_ACCOUNT)? {
            Some(payload) => serde_json::from_str::<RefusalBundle>(&payload)
                .ok()
                .filter(|bundle| bundle.version == REFUSAL_VERSION)
                .map(|bundle| bundle.accounts)
                .unwrap_or_default(),
            None => HashMap::new(),
        };
        let mut active = refusals;
        for profile in [SchoolAuthProfile::Science, SchoolAuthProfile::TokyoTech] {
            let liftable = active
                .get(&profile)
                .is_some_and(|refusal| !refusal.after_marker);
            if liftable && self.marker(profile.acceptance_key())? {
                active.remove(&profile);
            }
        }
        accounts.refusals = Some(active);
        Ok(())
    }

    fn write_refusals(
        &self,
        refusals: &HashMap<SchoolAuthProfile, Refusal>,
    ) -> Result<(), SchoolAuthError> {
        if refusals.is_empty() {
            return self
                .vault
                .delete(SCHOOL_REFUSAL_ACCOUNT)
                .map_err(SchoolAuthError::from);
        }
        let payload = serde_json::to_string(&RefusalBundle {
            version: REFUSAL_VERSION,
            accounts: refusals.clone(),
        })
        .map_err(|_| SchoolAuthError::storage("The school's refusal could not be encoded."))?;
        self.vault
            .store(SCHOOL_REFUSAL_ACCOUNT, &payload)
            .map_err(SchoolAuthError::from)
    }
}
