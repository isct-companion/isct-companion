//! The credentials as an encrypted backup carries them: the payload out, the
//! payload in, and whose login wins where both have one.

use super::{
    Accounts, CredentialAvailability, SchoolAuthError, SchoolAuthProfile, SchoolAuthService,
    SchoolCredentialBundle, SchoolCredentials,
};
use std::collections::HashMap;

impl SchoolAuthService {
    /// Returns the validated native credential bundle for Rust-owned encrypted
    /// cloud sync. This value must never cross the WebView IPC boundary. Only
    /// credentials the school accepted leave the device.
    pub(crate) fn export_sync_payload(&self) -> Result<String, SchoolAuthError> {
        let mut accounts = self.lock()?;
        self.unlock_accounts(&mut accounts)?;
        Self::sync_payload(accounts.verified.clone())
    }

    /// A credential backup's `payload` brought up to this device's logins, by
    /// the rule an import follows (`Accounts::merged_with_backup`).
    pub(crate) fn export_sync_payload_over(
        &self,
        payload: &str,
    ) -> Result<String, SchoolAuthError> {
        let backup = Self::parse_sync_payload(payload)?;
        let mut accounts = self.lock()?;
        self.unlock_accounts(&mut accounts)?;
        Self::sync_payload(accounts.merged_with_backup(backup))
    }

    /// Adds the logins of a credential backup, once Rust has authenticated and
    /// decrypted it, and returns every account saved now. A login this device
    /// already has stays, unless the school refused it: the backup may be
    /// older, and an account it lacks is no sign-out. The bundle synchronizes
    /// through iCloud Keychain, so dropping one would drop it on every Apple
    /// device. No plaintext is returned to the UI.
    pub(crate) fn import_sync_payload(
        &self,
        payload: &str,
    ) -> Result<Vec<SchoolAuthProfile>, SchoolAuthError> {
        let backup = Self::parse_sync_payload(payload)?;
        let mut accounts = self.lock()?;
        accounts.stale = true;
        self.unlock_accounts(&mut accounts)?;
        let merged = accounts.merged_with_backup(backup);
        let payload = self.write_accounts(&merged)?;
        // Drops the refusals of the credentials the import replaced.
        self.adopt(&mut accounts, Some(payload))?;
        self.note(&accounts);
        for profile in [SchoolAuthProfile::Science, SchoolAuthProfile::TokyoTech] {
            let credentials = accounts.verified.get(&profile).cloned();
            self.record_summary(
                profile,
                credentials.as_ref(),
                if credentials.is_some() {
                    CredentialAvailability::Available
                } else {
                    CredentialAvailability::NotConfigured
                },
            );
        }
        Ok(merged.into_keys().collect())
    }

    fn sync_payload(
        accounts: HashMap<SchoolAuthProfile, SchoolCredentials>,
    ) -> Result<String, SchoolAuthError> {
        serde_json::to_string(&SchoolCredentialBundle {
            version: 1,
            accounts,
        })
        .map_err(|_| SchoolAuthError::storage("School credentials could not be encoded."))
    }

    fn parse_sync_payload(
        payload: &str,
    ) -> Result<HashMap<SchoolAuthProfile, SchoolCredentials>, SchoolAuthError> {
        let mut bundle: SchoolCredentialBundle = serde_json::from_str(payload).map_err(|_| {
            SchoolAuthError::compatibility("Synced school credentials are invalid.")
        })?;
        if bundle.version != 1 {
            return Err(SchoolAuthError::compatibility(
                "Synced school credentials version is unsupported.",
            ));
        }
        for (profile, credentials) in &mut bundle.accounts {
            credentials.validate(*profile)?;
        }
        Ok(bundle.accounts)
    }
}

impl Accounts {
    /// The logins of a backup and of this device. One this device has wins,
    /// unless the school refused it; neither side lacking one is a sign-out.
    fn merged_with_backup(
        &self,
        mut backup: HashMap<SchoolAuthProfile, SchoolCredentials>,
    ) -> HashMap<SchoolAuthProfile, SchoolCredentials> {
        for (profile, credentials) in &self.verified {
            if self.refusal(*profile).is_none() || !backup.contains_key(profile) {
                backup.insert(*profile, credentials.clone());
            }
        }
        backup
    }
}
