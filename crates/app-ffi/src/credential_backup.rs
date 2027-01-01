//! The school logins in an encrypted file of the person's Google Drive, as on
//! the desktop.
use crate::{json::project, types::CredentialBackupState, SdkError, Session};
use app_core::cloud::CredentialBackup;

/// How many characters a new school-login backup password must have.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct CredentialPasswordLength {
    pub min: u32,
    pub max: u32,
}

#[uniffi::export]
pub fn credential_password_length() -> CredentialPasswordLength {
    let length = app_core::cloud::PASSWORD_LENGTH;
    CredentialPasswordLength {
        min: u32::try_from(length.min).unwrap_or(u32::MAX),
        max: u32::try_from(length.max).unwrap_or(u32::MAX),
    }
}

/// Core decides what a password does and keeps it only when that succeeded.
#[uniffi::export]
impl Session {
    pub async fn credential_backup_state(&self) -> Result<CredentialBackupState, SdkError> {
        self.run(|inner| async move {
            let files = inner.credential_files()?;
            let backup = CredentialBackup::new(&inner.credential_vault, &files);
            project(backup.state().await?)
        })
        .await
    }

    /// Opens an existing copy with `password` and adds the logins this device
    /// lacks; without one, encrypts this device's logins under `password`, a
    /// new one. Restored logins reach sync through the sessions' own
    /// credential signal.
    pub async fn enable_credential_backup(&self, password: String) -> Result<(), SdkError> {
        self.run(move |inner| async move {
            let files = inner.credential_files()?;
            let backup = CredentialBackup::new(&inner.credential_vault, &files);
            Ok(backup.enable(&password, inner.core.sessions()).await?)
        })
        .await
    }

    /// Encrypts the copy again under `new`, once `current` has opened it.
    pub async fn change_credential_backup_password(
        &self,
        current: String,
        new: String,
    ) -> Result<(), SdkError> {
        self.run(move |inner| async move {
            let files = inner.credential_files()?;
            let backup = CredentialBackup::new(&inner.credential_vault, &files);
            let change = backup.change_password(&current, &new, inner.core.sessions());
            Ok(change.await?)
        })
        .await
    }

    /// Forgets this device's password; the Drive file stays for other devices.
    pub async fn disable_credential_backup(&self) -> Result<(), SdkError> {
        self.run_blocking(|inner| {
            let files = inner.credential_files()?;
            Ok(CredentialBackup::new(&inner.credential_vault, &files).disable()?)
        })
        .await
    }

    /// Deletes the Drive file, which turns the sync off on every device.
    pub async fn delete_credential_backup(&self) -> Result<(), SdkError> {
        self.run(|inner| async move {
            let files = inner.credential_files()?;
            let backup = CredentialBackup::new(&inner.credential_vault, &files);
            Ok(backup.delete().await?)
        })
        .await
    }
}
