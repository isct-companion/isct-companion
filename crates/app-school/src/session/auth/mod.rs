//! The school accounts' credentials, kept in the secret vault: saving,
//! reading and checking them, their one-time passwords, and what the school
//! refused. Signing in with them is the sessions'.

mod backup;
mod credentials;
mod device_items;
mod markers;
mod matrix;
mod otp_enrollment;
mod otp_import;
mod otp_setup;
mod refusals;
mod status;
mod totp;

pub use credentials::{SchoolAuthProfile, SchoolCredentials};
pub use device_items::MoodleToken;
pub use matrix::{parse_matrix_text, MatrixPaste, MATRIX_ROWS};
pub(crate) use otp_enrollment::EnrollmentError;
pub use otp_import::{import_otp, OtpImportAccount, OtpImportError};
pub use otp_setup::otp_draft_text;
pub use status::{CredentialAvailability, CredentialSummary, SchoolCredentialStatus, STATUS_FILE};
pub(crate) use totp::upcoming_otps;
pub use totp::{OtpWindow, SchoolOtpCode};

#[cfg(test)]
use self::totp::current_otp_at;
use self::{credentials::digest, refusals::Refusal, totp::otp_config};
use crate::session::SchoolSignInProblem;
use app_infra::vault::{SecretError, SecretVault};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum SchoolAuthError {
    #[error("{0}")]
    InvalidInput(String),
    #[error(transparent)]
    Vault(#[from] SecretError),
    #[error("{0}")]
    Compatibility(String),
    #[error("{0}")]
    Storage(String),
    /// Signing out did not finish (what is left is named); the credentials
    /// stay saved, and signing out again redoes every step.
    #[error("Signing out did not finish: {0}")]
    SignOutIncomplete(String),
}

impl app_rules::error::Coded for SchoolAuthError {
    fn code(&self) -> app_rules::error::ErrorCode {
        use app_rules::error::ErrorCode as C;
        match self {
            Self::InvalidInput(_) => C::InvalidInput,
            Self::Vault(e) => e.code(),
            Self::Compatibility(_) => C::Compatibility,
            Self::Storage(_) => C::Storage,
            Self::SignOutIncomplete(_) => C::SignOutIncomplete,
        }
    }
}

impl SchoolAuthError {
    fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }

    fn compatibility(message: impl Into<String>) -> Self {
        Self::Compatibility(message.into())
    }

    fn storage(message: impl Into<String>) -> Self {
        Self::Storage(message.into())
    }
}

const SCHOOL_CREDENTIAL_ACCOUNT: &str = "school-accounts";

/// The synchronized item: credentials the school accepted on some device.
#[derive(Deserialize, Serialize)]
struct SchoolCredentialBundle {
    version: u8,
    accounts: HashMap<SchoolAuthProfile, SchoolCredentials>,
}

/// The verified credentials a sign-in on its own uses, and why the school
/// turned them down if it already did.
#[derive(Clone, Debug)]
pub(crate) struct SignInCredentials {
    pub credentials: SchoolCredentials,
    pub refusal: Option<SchoolSignInProblem>,
}

#[derive(Default)]
struct Accounts {
    /// The synchronized payload `verified` was parsed from; `None` before the
    /// first read in this process.
    payload: Option<Option<String>>,
    verified: HashMap<SchoolAuthProfile, SchoolCredentials>,
    /// Read once: only this process writes the device-local item.
    refusals: Option<HashMap<SchoolAuthProfile, Refusal>>,
    /// Another device may have replaced the synchronized item since it was
    /// read (`refresh`).
    stale: bool,
    unsaved_refusals: HashSet<SchoolAuthProfile>,
}

pub struct SchoolAuthService {
    vault: Arc<dyn SecretVault>,
    // Only this native process holds unlocked credentials; never persisted here.
    accounts: Mutex<Accounts>,
    /// The refusal each account shows, as the vault was last read. Never
    /// locked across vault I/O, so drawing it never waits for the vault.
    shown: Mutex<HashMap<SchoolAuthProfile, (SchoolSignInProblem, bool)>>,
    /// Held across a saved session's vault I/O: two writes spread over
    /// several items must not interleave (`secret_parts`).
    session_items: Mutex<()>,
    /// Accounts whose saved credentials this process's vault read did not
    /// find. Kept in memory only: a read that comes back empty once (iCloud
    /// Keychain mid-sync, a locked keychain) must not erase the saved
    /// metadata, or nothing would read the vault again (`configured`).
    missing: Mutex<HashSet<SchoolAuthProfile>>,
    status_path: Option<std::path::PathBuf>,
}

impl SchoolAuthService {
    /// Accounts whose markers stay in the vault: tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new(vault: impl SecretVault + 'static) -> Self {
        Self {
            vault: Arc::new(vault),
            accounts: Mutex::new(Accounts::default()),
            shown: Mutex::default(),
            session_items: Mutex::default(),
            missing: Mutex::default(),
            status_path: None,
        }
    }

    /// The demo scene's accounts: both connected with made-up
    /// credentials, validated and written through the same bundle a sign-in
    /// writes. The vault and the status markers live in memory, so each
    /// launch starts from the scene.
    #[cfg(feature = "demo")]
    pub fn demo() -> Result<Self, SchoolAuthError> {
        let service = Self {
            vault: Arc::new(app_infra::vault::MemoryVault::default()),
            accounts: Mutex::new(Accounts::default()),
            shown: Mutex::default(),
            session_items: Mutex::default(),
            missing: Mutex::default(),
            // No file: the markers live in the vault, as long as it does.
            status_path: None,
        };
        let mut accounts = HashMap::from([
            (
                SchoolAuthProfile::Science,
                SchoolCredentials {
                    username: "demo.student".into(),
                    password: "demo".into(),
                    otp_secret: "JBSWY3DPEHPK3PXP".into(),
                    matrix: String::new(),
                },
            ),
            (
                SchoolAuthProfile::TokyoTech,
                SchoolCredentials {
                    username: "25B00000".into(),
                    password: "demo".into(),
                    otp_secret: String::new(),
                    matrix: "A".repeat(70),
                },
            ),
        ]);
        for (profile, credentials) in &mut accounts {
            credentials.validate(*profile)?;
        }
        service.write_accounts(&accounts)?;
        Ok(service)
    }

    pub fn with_status_cache(vault: impl SecretVault + 'static, path: std::path::PathBuf) -> Self {
        Self {
            vault: Arc::new(vault),
            accounts: Mutex::new(Accounts::default()),
            shown: Mutex::default(),
            session_items: Mutex::default(),
            missing: Mutex::default(),
            status_path: Some(path),
        }
    }

    /// The device's vault, for the secrets other parts of Core keep in it.
    pub fn vault(&self) -> &dyn SecretVault {
        self.vault.as_ref()
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Accounts>, SchoolAuthError> {
        self.accounts
            .lock()
            .map_err(|_| SchoolAuthError::storage("Credential cache unavailable"))
    }

    /// The next use reads the synchronized item again, where another device
    /// can replace it. Core calls this only when the person retries, saves
    /// credentials or imports a credential file: the moments a password
    /// changed elsewhere is found (`approach/school-password-submission-limit`).
    pub(crate) fn refresh(&self) {
        if let Ok(mut accounts) = self.accounts.lock() {
            accounts.stale = true;
        }
        if let Ok(mut missing) = self.missing.lock() {
            missing.clear();
        }
    }

    // The mutex covers the complete read-modify-write operation, so saving one
    // account cannot overwrite a concurrent update to the other account. The
    // synchronized item is read at its first use and again after `refresh`,
    // on every platform; nothing reads it at launch.
    fn unlock_accounts(&self, accounts: &mut Accounts) -> Result<(), SchoolAuthError> {
        if accounts.payload.is_none() || accounts.stale {
            let payload = self.vault.load(SCHOOL_CREDENTIAL_ACCOUNT)?;
            self.adopt(accounts, payload)?;
        }
        accounts.stale = false;
        Ok(())
    }

    /// Takes `payload` as the synchronized item's content, read or just
    /// written: writes are never read back, since on the macOS login keychain
    /// a read can ask for the password.
    fn adopt(
        &self,
        accounts: &mut Accounts,
        payload: Option<String>,
    ) -> Result<(), SchoolAuthError> {
        if accounts.payload.as_ref() != Some(&payload) {
            let parsed = match &payload {
                Some(payload) => {
                    let bundle: SchoolCredentialBundle =
                        serde_json::from_str(payload).map_err(|_| {
                            SchoolAuthError::compatibility("Stored school credentials are invalid.")
                        })?;
                    if bundle.version != 1 {
                        return Err(SchoolAuthError::compatibility(
                            "Stored school credentials version is unsupported.",
                        ));
                    }
                    bundle.accounts
                }
                None => HashMap::new(),
            };
            let mut verified = HashMap::new();
            for (profile, mut credentials) in parsed {
                credentials
                    .validate(profile)
                    .map_err(|error| SchoolAuthError::compatibility(error.to_string()))?;
                verified.insert(profile, credentials);
            }
            accounts.verified = verified;
            accounts.payload = Some(payload);
        }
        self.read_refusals(accounts)?;
        // A refusal of credentials that are no longer the verified ones
        // says nothing any more.
        let mut refusals = accounts.refusals();
        let before = refusals.len();
        refusals.retain(|profile, refusal| {
            accounts
                .verified
                .get(profile)
                .is_some_and(|verified| digest(verified) == refusal.credentials)
        });
        if refusals.len() != before {
            self.drop_refusals(accounts, refusals);
        }
        Ok(())
    }

    fn write_accounts(
        &self,
        accounts: &HashMap<SchoolAuthProfile, SchoolCredentials>,
    ) -> Result<String, SchoolAuthError> {
        let payload = serde_json::to_string(&SchoolCredentialBundle {
            version: 1,
            accounts: accounts.clone(),
        })
        .map_err(|_| SchoolAuthError::storage("School credentials could not be encoded."))?;
        self.vault.store(SCHOOL_CREDENTIAL_ACCOUNT, &payload)?;
        Ok(payload)
    }

    /// The school accepted `credentials`: they become the verified,
    /// synchronized credentials, and a refusal of the profile goes. Only the
    /// credentials' write decides the result: a refusal that could not be
    /// deleted is gone from memory all the same (`drop_refusals`).
    pub fn promote(
        &self,
        profile: SchoolAuthProfile,
        credentials: &SchoolCredentials,
    ) -> Result<(), SchoolAuthError> {
        // Only what a later sign-in on its own can use is kept.
        credentials.clone().validate(profile)?;
        let mut accounts = self.lock()?;
        self.unlock_accounts(&mut accounts)?;
        if accounts.verified.get(&profile) != Some(credentials) {
            let mut verified = accounts.verified.clone();
            verified.insert(profile, credentials.clone());
            let payload = self.write_accounts(&verified)?;
            self.adopt(&mut accounts, Some(payload))?;
        }
        self.accepted(&mut accounts, profile)?;
        if profile == SchoolAuthProfile::Science {
            let _ = self.delete_enrollment();
        }
        self.record_summary(
            profile,
            Some(credentials),
            CredentialAvailability::Available,
        );
        Ok(())
    }

    /// The verified credentials and their refusal, read now.
    pub(crate) fn sign_in_credentials(
        &self,
        profile: SchoolAuthProfile,
    ) -> Result<Option<SignInCredentials>, SchoolAuthError> {
        let credentials = self.load(profile)?;
        let accounts = self.lock()?;
        self.note(&accounts);
        Ok(credentials.map(|credentials| SignInCredentials {
            refusal: accounts
                .refusal(profile)
                .map(|refusal| refusal.problem.clone()),
            credentials,
        }))
    }

    /// Blank fields keep the verified credentials as the vault holds them at
    /// this moment.
    pub fn resolve(
        &self,
        profile: SchoolAuthProfile,
        mut credentials: SchoolCredentials,
    ) -> Result<SchoolCredentials, SchoolAuthError> {
        let status_expected_saved = self
            .cached_status()
            .map(|status| match profile {
                SchoolAuthProfile::Science => status.science.saved,
                SchoolAuthProfile::TokyoTech => status.tokyo_tech.saved,
            })
            .unwrap_or(false);
        if let Some(saved) = self.load(profile)? {
            if credentials.username.trim().is_empty() {
                credentials.username = saved.username;
            }
            if credentials.password.is_empty() {
                credentials.password = saved.password;
            }
            if credentials.otp_secret.trim().is_empty() {
                credentials.otp_secret = saved.otp_secret;
            }
            if credentials.matrix.trim().is_empty() {
                credentials.matrix = saved.matrix;
            }
        } else if status_expected_saved
            && (credentials.password.is_empty()
                || match profile {
                    SchoolAuthProfile::Science => credentials.otp_secret.trim().is_empty(),
                    SchoolAuthProfile::TokyoTech => credentials.matrix.trim().is_empty(),
                })
        {
            return Err(SchoolAuthError::InvalidInput(
                "Saved credentials were not found in the system credential vault. Enter them again."
                    .into(),
            ));
        }
        if profile == SchoolAuthProfile::Science && credentials.otp_secret.trim().is_empty() {
            if let Some((owner, secret)) = self.enrolled_otp()? {
                if credentials.username.trim().is_empty() {
                    credentials.username.clone_from(&owner);
                }
                if credentials.username.trim() == owner {
                    credentials.otp_secret = secret;
                }
            }
        }
        credentials.validate_input(profile)?;
        Ok(credentials)
    }

    /// The verified credentials.
    pub fn load(
        &self,
        profile: SchoolAuthProfile,
    ) -> Result<Option<SchoolCredentials>, SchoolAuthError> {
        let expected_saved = self
            .cached_status()
            .map(|status| match profile {
                SchoolAuthProfile::Science => status.science.saved,
                SchoolAuthProfile::TokyoTech => status.tokyo_tech.saved,
            })
            .unwrap_or(false);
        let mut accounts = self.lock()?;
        if let Err(error) = self.unlock_accounts(&mut accounts) {
            self.record_summary(profile, None, CredentialAvailability::AccessDenied);
            return Err(error);
        }
        let credentials = accounts.verified.get(&profile).cloned();
        let availability = if credentials.is_some() {
            CredentialAvailability::Available
        } else if expected_saved {
            CredentialAvailability::Missing
        } else {
            CredentialAvailability::NotConfigured
        };
        if let Ok(mut missing) = self.missing.lock() {
            if availability == CredentialAvailability::Missing {
                missing.insert(profile);
            } else {
                missing.remove(&profile);
            }
        }
        self.record_summary(profile, credentials.as_ref(), availability);
        Ok(credentials)
    }

    pub fn delete(&self, profile: SchoolAuthProfile) -> Result<bool, SchoolAuthError> {
        let mut accounts = self.lock()?;
        self.unlock_accounts(&mut accounts)?;
        let mut verified = accounts.verified.clone();
        verified.remove(&profile);
        if profile == SchoolAuthProfile::Science {
            self.delete_enrollment()?;
            if let Some(mut status) = self.cached_status() {
                if !status.science.saved {
                    status.science = CredentialSummary::default();
                    self.write_status(&status);
                }
            }
        }
        let payload = self.write_accounts(&verified)?;
        // Drops the profile's refusal with its credentials.
        self.adopt(&mut accounts, Some(payload))?;
        self.note(&accounts);
        drop(accounts);
        // Signing out also forgets the LMS token; students cannot revoke it.
        let _ = self.delete_moodle_token(profile);
        self.record_summary(profile, None, CredentialAvailability::NotConfigured);
        Ok(true)
    }
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    use ts_rs::TS;
    vec![
        SchoolAuthProfile::decl(cfg),
        SchoolCredentials::decl(cfg),
        CredentialAvailability::decl(cfg),
        CredentialSummary::decl(cfg),
        SchoolCredentialStatus::decl(cfg),
        SchoolOtpCode::decl(cfg),
    ]
}

#[cfg(test)]
#[path = "../../tests/school__session__auth.rs"]
mod tests;
