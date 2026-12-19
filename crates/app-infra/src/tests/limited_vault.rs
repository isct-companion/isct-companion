use crate::vault::{vault_item, SecretError, SecretVault};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// A vault that refuses what its items cannot hold, as Credential Manager
/// does past 2560 bytes of UTF-16, and records the accounts it was asked for.
#[derive(Clone)]
pub struct LimitedVault {
    pub items: Arc<Mutex<HashMap<String, String>>>,
    limit: Option<usize>,
    pub touched: Arc<Mutex<Vec<String>>>,
}

impl LimitedVault {
    pub fn with_limit(limit: Option<usize>) -> Self {
        Self {
            items: Arc::default(),
            limit,
            touched: Arc::default(),
        }
    }

    pub fn parts(&self) -> usize {
        let items = self.items.lock().unwrap();
        items.keys().filter(|key| key.contains(".part-")).count()
    }

    fn touch(&self, account: &str) {
        self.touched.lock().unwrap().push(account.into());
    }
}

impl SecretVault for LimitedVault {
    fn store(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        self.touch(account);
        // Every account it holds has a place in the platform keychain.
        vault_item(account)?;
        if self
            .limit
            .is_some_and(|limit| secret.encode_utf16().count() > limit)
        {
            return Err(SecretError::Access("too long for one item".into()));
        }
        self.items
            .lock()
            .unwrap()
            .insert(account.into(), secret.into());
        Ok(())
    }

    fn load(&self, account: &str) -> Result<Option<String>, SecretError> {
        self.touch(account);
        Ok(self.items.lock().unwrap().get(account).cloned())
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.touch(account);
        self.items.lock().unwrap().remove(account);
        Ok(())
    }

    fn item_limit(&self) -> Option<usize> {
        self.limit
    }
}
