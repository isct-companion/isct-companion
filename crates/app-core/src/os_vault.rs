//! The desktop's system vault, for the app and for `isctcomp`: the login
//! keychain on macOS, Credential Manager on Windows, and iCloud Keychain for
//! the school logins of a build that may use it. Phones bring their own
//! (`ports::SecretVault`), and what is kept in it is the callers' to decide.

use app_infra::vault::{vault_item, SecretError, SecretVault};

/// The service the installed app keeps its items under: its `productName`,
/// which the development apps replace with their own.
pub const APP_SERVICE: &str = "IsctCompanion";

fn access(message: impl Into<String>) -> SecretError {
    SecretError::Access(message.into())
}

fn validate_secret(secret: &str) -> Result<(), SecretError> {
    if secret.is_empty() || secret.len() > 64 * 1024 {
        return Err(SecretError::InvalidPayload);
    }
    Ok(())
}

/// Reads, writes and deletes go to exactly one item each; a denied read is an
/// error, never a missing item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OsVault {
    service: String,
    #[cfg(target_os = "macos")]
    icloud_keychain: bool,
}

impl OsVault {
    /// Keeps every item on this device, under `service`.
    pub fn local(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            #[cfg(target_os = "macos")]
            icloud_keychain: false,
        }
    }

    /// Keeps the synchronized items in iCloud Keychain instead, where every
    /// shell finds them under one identity. That keychain needs the
    /// keychain-access-groups entitlement (errSecMissingEntitlement, -34018),
    /// which only a build signed with the team's profile carries.
    #[cfg(target_os = "macos")]
    pub fn with_icloud_keychain(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            icloud_keychain: true,
        }
    }

    fn entry(&self, account: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(&self.service, &vault_item(account)?.key)
            .map_err(|_| access("OS credential vault is unavailable."))
    }

    #[cfg(target_os = "macos")]
    fn synced(
        &self,
        account: &str,
    ) -> Result<Option<security_framework::passwords::PasswordOptions>, SecretError> {
        let item = vault_item(account)?;
        if !self.icloud_keychain || !item.synchronized {
            return Ok(None);
        }
        let mut options = security_framework::passwords::PasswordOptions::new_generic_password(
            item.service,
            &item.key,
        );
        options.set_access_synchronized(Some(true));
        options.use_protected_keychain();
        Ok(Some(options))
    }
}

impl SecretVault for OsVault {
    fn store(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        validate_secret(secret)?;
        #[cfg(target_os = "macos")]
        if let Some(options) = self.synced(account)? {
            return security_framework::passwords::set_generic_password_options(
                secret.as_bytes(),
                options,
            )
            .map_err(|error| icloud("write", error));
        }
        self.entry(account)?
            .set_password(secret)
            .map_err(|_| access("OS credential vault write failed."))
    }

    fn load(&self, account: &str) -> Result<Option<String>, SecretError> {
        #[cfg(target_os = "macos")]
        if let Some(options) = self.synced(account)? {
            return match security_framework::passwords::generic_password(options) {
                Ok(bytes) => String::from_utf8(bytes)
                    .map(Some)
                    .map_err(|_| access("iCloud Keychain contains invalid credentials.")),
                Err(error) if error.code() == ITEM_NOT_FOUND => Ok(None),
                Err(error) => Err(icloud("read", error)),
            };
        }
        match self.entry(account)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            // Cancellation/denied access must not be mistaken for missing passwords.
            Err(_) => Err(access("OS credential vault read failed.")),
        }
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        #[cfg(target_os = "macos")]
        if let Some(options) = self.synced(account)? {
            return match security_framework::passwords::delete_generic_password_options(options) {
                Err(error) if error.code() != ITEM_NOT_FOUND => Err(icloud("delete", error)),
                _ => Ok(()),
            };
        }
        match self.entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(access("OS credential vault delete failed.")),
        }
    }

    // A Credential Manager item holds 2560 bytes, and keyring writes UTF-16.
    #[cfg(windows)]
    fn item_limit(&self) -> Option<usize> {
        Some(1280)
    }
}

/// errSecItemNotFound
#[cfg(target_os = "macos")]
const ITEM_NOT_FOUND: i32 = -25300;

#[cfg(target_os = "macos")]
fn icloud(what: &str, error: security_framework::base::Error) -> SecretError {
    access(format!(
        "iCloud Keychain {what} failed (OSStatus {}).",
        error.code()
    ))
}

#[cfg(test)]
#[path = "tests/os_vault.rs"]
mod tests;
