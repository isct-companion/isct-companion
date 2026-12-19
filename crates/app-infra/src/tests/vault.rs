use super::{SecretError, SecretVault};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// Keeps what it is given, and keeps the real keychain out. A clone is the
/// same vault.
#[derive(Clone, Default)]
pub struct MemoryVault(pub Arc<Mutex<HashMap<String, String>>>);

impl SecretVault for MemoryVault {
    fn store(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(account.into(), secret.into());
        Ok(())
    }
    fn load(&self, account: &str) -> Result<Option<String>, SecretError> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }
    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

/// No account is set up.
pub struct NoVault;

impl SecretVault for NoVault {
    fn store(&self, _: &str, _: &str) -> Result<(), SecretError> {
        Ok(())
    }
    fn load(&self, _: &str) -> Result<Option<String>, SecretError> {
        Ok(None)
    }
    fn delete(&self, _: &str) -> Result<(), SecretError> {
        Ok(())
    }
}
