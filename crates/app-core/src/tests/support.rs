//! What tests in several files need: a folder, an empty data store and a
//! vault. A fake one file needs stays in that file.

use crate::{
    data::DataStore,
    ports::{SecretError, SecretVault},
};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

#[cfg(feature = "desktop-workspaces")]
pub(crate) fn course_files(store: &DataStore) -> crate::course_files::CourseFiles {
    let files = crate::course_files::CourseFiles::new(store.clone(), Default::default());
    files.start(store.paths().root().join("files")).unwrap();
    files
}

/// A path for `name` that no other test has. Nothing is there yet.
///
/// A run's folders are together and the next run an hour later removes them:
/// a `tempfile::TempDir` would have to outlive every store opened inside it,
/// and tests that kept no guard left theirs behind for good.
pub(crate) fn folder(name: &str) -> PathBuf {
    static RUN: LazyLock<PathBuf> = LazyLock::new(|| {
        let runs = std::env::temp_dir().join("isct-core-tests");
        for run in fs::read_dir(&runs).into_iter().flatten().flatten() {
            let age = run.metadata().and_then(|entry| entry.modified()).ok();
            if age.and_then(|at| at.elapsed().ok()) > Some(Duration::from_secs(3600)) {
                let _ = fs::remove_dir_all(run.path());
            }
        }
        let run = runs.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&run).unwrap();
        run
    });
    RUN.join(format!("{name}-{}", uuid::Uuid::new_v4()))
}

/// `folder`, made.
pub(crate) fn made_folder(name: &str) -> PathBuf {
    let path = folder(name);
    fs::create_dir_all(&path).unwrap();
    path
}

/// An empty data store in a folder of its own.
pub(crate) fn data(name: &str) -> DataStore {
    DataStore::initialize_dir(folder(name)).unwrap().0
}

/// Keeps what it is given, and keeps the real keychain out. A clone is the
/// same vault.
#[derive(Clone, Default)]
pub(crate) struct MemoryVault(pub(crate) Arc<Mutex<HashMap<String, String>>>);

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
pub(crate) struct NoVault;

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
