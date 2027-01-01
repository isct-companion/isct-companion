//! The key store: the shell's Keychain or Keystore behind Core's secret vault,
//! and where an account is kept in it.
use crate::{types::ErrorCode, SdkError};
use app_core::ports as core;
use std::sync::Arc;

#[uniffi::export(rust, foreign)]
pub trait NativeVault: Send + Sync {
    fn load(&self, account: String) -> Result<Option<String>, SdkError>;
    fn store(&self, account: String, secret: String) -> Result<(), SdkError>;
    fn delete(&self, account: String) -> Result<(), SdkError>;
}

/// Keychain location of a `NativeVault` account, shared with the desktop app.
#[derive(Clone, Debug, uniffi::Record)]
pub struct VaultItem {
    pub service: String,
    pub key: String,
    /// Store as an iCloud Keychain / backed-up item rather than device-only.
    pub synchronized: bool,
}

#[uniffi::export]
pub fn vault_item(account: String) -> Result<VaultItem, SdkError> {
    let item = core::vault_item(&account)
        .map_err(|error| SdkError::new(ErrorCode::InvalidInput, error))?;
    Ok(VaultItem {
        service: item.service.into(),
        key: item.key,
        synchronized: item.synchronized,
    })
}

#[derive(Clone)]
pub(crate) struct Vault(pub Arc<dyn NativeVault>);
impl core::SecretVault for Vault {
    fn load(&self, account: &str) -> Result<Option<String>, core::SecretError> {
        self.0.load(account.into()).map_err(vault_error)
    }
    fn store(&self, account: &str, secret: &str) -> Result<(), core::SecretError> {
        self.0
            .store(account.into(), secret.into())
            .map_err(vault_error)
    }
    fn delete(&self, account: &str) -> Result<(), core::SecretError> {
        self.0.delete(account.into()).map_err(vault_error)
    }
}

fn vault_error(error: SdkError) -> core::SecretError {
    let failure = error.failure();
    match failure.code {
        ErrorCode::Callback => core::SecretError::Callback(failure.detail),
        _ => core::SecretError::Access(failure.to_string()),
    }
}
