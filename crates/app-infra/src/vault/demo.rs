//! The vault of the demo, which keeps nothing once it ends.

use super::{SecretError, SecretVault};
use std::{collections::HashMap, sync::Mutex};

/// A vault that lives as long as the process: the demo's school accounts
/// and their status markers (`SchoolAuthService::demo`).
#[derive(Default)]
pub struct MemoryVault(Mutex<HashMap<String, String>>);

impl SecretVault for MemoryVault {
    fn store(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        self.items()?.insert(account.to_owned(), secret.to_owned());
        Ok(())
    }

    fn load(&self, account: &str) -> Result<Option<String>, SecretError> {
        Ok(self.items()?.get(account).cloned())
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.items()?.remove(account);
        Ok(())
    }
}

impl MemoryVault {
    fn items(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, String>>, SecretError> {
        self.0
            .lock()
            .map_err(|_| SecretError::Access("demo vault poisoned".into()))
    }
}
