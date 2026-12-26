//! Define vault access, item identities and splitting while platforms own the keychain.

use app_rules::error::{Coded, ErrorCode};
use thiserror::Error;

#[cfg(feature = "demo")]
mod demo;
pub mod secret_parts;
#[cfg(feature = "demo")]
pub use demo::MemoryVault;
#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::unwrap_used)] // Test doubles also built for dependents’ tests.
#[path = "../tests/vault.rs"]
pub mod test_support;

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum SecretError {
    #[error("Native vault callback failed: {0}")]
    Callback(String),
    #[error("Secret account is not allowed.")]
    InvalidAccount,
    #[error("Secret payload is invalid.")]
    InvalidPayload,
    #[error("{0}")]
    Access(String),
}

impl Coded for SecretError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Callback(_) => ErrorCode::Callback,
            Self::InvalidAccount | Self::InvalidPayload => ErrorCode::Internal,
            Self::Access(_) => ErrorCode::VaultUnavailable,
        }
    }
}

pub trait SecretVault: Send + Sync {
    fn store(&self, account: &str, secret: &str) -> Result<(), SecretError>;
    fn load(&self, account: &str) -> Result<Option<String>, SecretError>;
    fn delete(&self, account: &str) -> Result<(), SecretError>;
    /// The longest secret one item holds, in UTF-16 code units; `None` on a
    /// platform without such a limit. Core spreads a long saved session over
    /// several items only under a limit (`secret_parts`).
    fn item_limit(&self) -> Option<usize> {
        None
    }
}

/// Keychain service every shell stores its secrets under.
pub const VAULT_SERVICE: &str = "app.isctcompanion";

/// Where a vault account lives in the platform keychain. Shells use the same
/// identity, so a school login synchronized through iCloud Keychain on one
/// Apple device signs in on the others.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultItem {
    pub service: &'static str,
    pub key: String,
    /// School logins and the anonymous identity's synchronized copy follow
    /// the person across devices; OAuth tokens, the
    /// credential-sync password and Core's school sessions stay on the device.
    pub synchronized: bool,
}

/// The keychain key of `account`, under `VAULT_SERVICE`.
fn vault_key(account: &str) -> Result<String, SecretError> {
    let suffix = match account {
        "school-accounts" => "passwords.school-accounts",
        "school-sign-out-science"
        | "school-sign-out-tokyo-tech"
        | "school-accepted-science"
        | "school-accepted-tokyo-tech" => {
            return Ok(format!("{VAULT_SERVICE}.passwords.{account}"))
        }
        "school-otp-enrollment" => "passwords.school-otp-enrollment",
        "school-otp-only" => "passwords.school-otp-only",
        "school-refusals" => "passwords.school-refusals",
        "sciencetokyoexam" => "passwords.sciencetokyoexam",
        "anonymous-identity" => "passwords.anonymous-identity",
        "anonymous-identity-synced" => "passwords.anonymous-identity-synced",
        "anonymous-identity-pending" => "passwords.anonymous-identity-pending",
        "google-drive" => "passwords.google-drive",
        "icloud" => "passwords.icloud",
        "cloud-credential-sync" => "passwords.cloud-credential-sync",
        "lms-token-science" => "passwords.lms-token-science",
        "school-session-science" => "passwords.school-session-science",
        "school-session-tokyo-tech" => "passwords.school-session-tokyo-tech",
        part if secret_parts::is_part(part) => {
            return Ok(format!("{VAULT_SERVICE}.passwords.{part}"))
        }
        _ => return Err(SecretError::InvalidAccount),
    };
    Ok(format!("{VAULT_SERVICE}.{suffix}"))
}

pub fn vault_item(account: &str) -> Result<VaultItem, SecretError> {
    Ok(VaultItem {
        service: VAULT_SERVICE,
        key: vault_key(account)?,
        // The anonymous identity follows the person once certified; its
        // device copy and a waiting signature stay here.
        synchronized: matches!(account, "school-accounts" | "anonymous-identity-synced"),
    })
}
