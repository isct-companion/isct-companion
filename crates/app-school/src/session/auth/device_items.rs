//! What the school gave an account that only this device's vault keeps: the
//! LMS token and the saved school session.

use super::{SchoolAuthError, SchoolAuthProfile, SchoolAuthService};
use app_infra::vault::secret_parts;
use serde::{Deserialize, Serialize};

/// A Moodle mobile web-service token. It lives only in memory and in the OS
/// vault; `Debug` never prints it and it has no `Serialize`.
#[derive(Clone, Eq, PartialEq)]
pub struct MoodleToken(String);

impl MoodleToken {
    pub fn new(token: String) -> Self {
        Self(token)
    }

    /// The raw value, for the one form field or file query that carries it.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for MoodleToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("MoodleToken([redacted])")
    }
}

/// The vault record of a token. Device-only (see `ports::vault_item`).
#[derive(Deserialize, Serialize)]
struct StoredMoodleToken {
    version: u8,
    token: String,
}

const MOODLE_TOKEN_VERSION: u8 = 2;

/// Only the Science profile has an LMS.
fn moodle_token_account(profile: SchoolAuthProfile) -> Option<&'static str> {
    match profile {
        SchoolAuthProfile::Science => Some("lms-token-science"),
        SchoolAuthProfile::TokyoTech => None,
    }
}

/// The device-only item that keeps the account's school session
/// (`session::store`).
fn session_account(profile: SchoolAuthProfile) -> &'static str {
    match profile {
        SchoolAuthProfile::Science => "school-session-science",
        SchoolAuthProfile::TokyoTech => "school-session-tokyo-tech",
    }
}

impl SchoolAuthService {
    /// The profile's stored token. A record this version cannot read is
    /// deleted, and so is one of an account with no saved credentials (a
    /// sign-out that did not finish, a deletion on another device): a token
    /// is never used for an account that is not saved.
    pub fn load_moodle_token(
        &self,
        profile: SchoolAuthProfile,
    ) -> Result<Option<MoodleToken>, SchoolAuthError> {
        let Some(account) = moodle_token_account(profile) else {
            return Ok(None);
        };
        if !self.configured(profile) {
            self.vault.delete(account)?;
            return Ok(None);
        }
        let Some(payload) = self.vault.load(account)? else {
            return Ok(None);
        };
        let stored = serde_json::from_str::<StoredMoodleToken>(&payload)
            .ok()
            .filter(|stored| stored.version == MOODLE_TOKEN_VERSION && !stored.token.is_empty());
        match stored {
            Some(stored) => Ok(Some(MoodleToken(stored.token))),
            None => {
                self.vault.delete(account)?;
                Ok(None)
            }
        }
    }

    pub fn store_moodle_token(
        &self,
        profile: SchoolAuthProfile,
        token: &MoodleToken,
    ) -> Result<(), SchoolAuthError> {
        let account = moodle_token_account(profile)
            .ok_or_else(|| SchoolAuthError::invalid("This school account has no LMS."))?;
        let payload = serde_json::to_string(&StoredMoodleToken {
            version: MOODLE_TOKEN_VERSION,
            token: token.0.clone(),
        })
        .map_err(|_| SchoolAuthError::storage("The LMS token could not be encoded."))?;
        self.vault
            .store(account, &payload)
            .map_err(SchoolAuthError::from)
    }

    pub(crate) fn delete_moodle_token(
        &self,
        profile: SchoolAuthProfile,
    ) -> Result<(), SchoolAuthError> {
        match moodle_token_account(profile) {
            Some(account) => self.vault.delete(account).map_err(SchoolAuthError::from),
            None => Ok(()),
        }
    }

    /// The account's saved school session, as the sessions wrote it.
    pub(crate) fn load_session(
        &self,
        profile: SchoolAuthProfile,
    ) -> Result<Option<String>, SchoolAuthError> {
        let _items = self.session_items.lock();
        Ok(secret_parts::load(
            self.vault.as_ref(),
            session_account(profile),
        )?)
    }

    pub(crate) fn store_session(
        &self,
        profile: SchoolAuthProfile,
        session: &str,
    ) -> Result<(), SchoolAuthError> {
        let _items = self.session_items.lock();
        Ok(secret_parts::store(
            self.vault.as_ref(),
            session_account(profile),
            session,
        )?)
    }

    pub(crate) fn delete_session(&self, profile: SchoolAuthProfile) -> Result<(), SchoolAuthError> {
        let _items = self.session_items.lock();
        Ok(secret_parts::delete(
            self.vault.as_ref(),
            session_account(profile),
        )?)
    }
}
