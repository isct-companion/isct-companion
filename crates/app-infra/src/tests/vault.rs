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

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

/// Count vault accesses and script a platform denial for a particular key.
#[derive(Clone, Default)]
pub struct ScriptedVault {
    pub inner: MemoryVault,
    pub reads: Arc<AtomicUsize>,
    pub writes: Arc<AtomicUsize>,
    pub fail_read: Arc<AtomicBool>,
    pub fail_write: Arc<AtomicBool>,
    limit: Arc<Mutex<Option<(String, usize)>>>,
    retained: Arc<Mutex<Option<String>>>,
}

impl ScriptedVault {
    pub fn limit_writes(&self, account: &str, allowed: usize) {
        *self.limit.lock().unwrap() = Some((account.into(), allowed));
    }
    pub fn allow_writes(&self) {
        *self.limit.lock().unwrap() = None;
    }
    pub fn deny_delete(&self, account: &str) {
        *self.retained.lock().unwrap() = Some(account.into());
    }
}

impl SecretVault for ScriptedVault {
    fn load(&self, account: &str) -> Result<Option<String>, SecretError> {
        self.reads.fetch_add(1, SeqCst);
        if self.fail_read.load(SeqCst) {
            return Err(SecretError::Access("locked".into()));
        }
        self.inner.load(account)
    }
    fn store(&self, account: &str, value: &str) -> Result<(), SecretError> {
        self.writes.fetch_add(1, SeqCst);
        if self.fail_write.load(SeqCst) {
            return Err(SecretError::Access("write denied".into()));
        }
        if let Some((_, left)) = self
            .limit
            .lock()
            .unwrap()
            .as_mut()
            .filter(|(key, _)| key == account)
        {
            *left = left
                .checked_sub(1)
                .ok_or_else(|| SecretError::Access("denied".into()))?;
        }
        self.inner.store(account, value)
    }
    fn delete(&self, account: &str) -> Result<(), SecretError> {
        if self.retained.lock().unwrap().as_deref() == Some(account) {
            return Err(SecretError::Access("denied".into()));
        }
        self.inner.delete(account)
    }
}
