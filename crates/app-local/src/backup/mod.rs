//! Exports and restores the store's user records, leaving cloud transport to callers.
use crate::store::{DataError, DataStore, RestoreChanges, WorkspaceChangeSource};
use app_rules::error::{Coded, ErrorCode as C};
use app_rules::merge::old_copy;
use automerge::AutoCommit;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error(transparent)]
    Data(#[from] DataError),
    #[error("{0}")]
    Invalid(String),
    #[error("backup exceeds the 32 MiB safety limit")]
    TooLarge,
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Storage(#[from] std::io::Error),
}

#[derive(Clone)]
pub struct BackupService {
    store: DataStore,
}

impl BackupService {
    pub fn new(store: DataStore) -> Self {
        Self { store }
    }

    pub fn snapshot(&self) -> Result<Value, BackupError> {
        Ok(self.store.export_document()?)
    }

    /// The person's document, which clouds keep.
    pub fn document(&self) -> Result<AutoCommit, BackupError> {
        Ok(self.store.user_document()?)
    }

    pub fn document_info(&self) -> Result<(String, i64), BackupError> {
        Ok(self.store.document_info()?)
    }

    pub fn merge(
        &self,
        document: &mut AutoCommit,
        source: WorkspaceChangeSource,
    ) -> Result<(), BackupError> {
        Ok(self.store.merge_document(document, source)?)
    }

    /// Goes back to `state`, an earlier state of `head` (`DataStore::restore`).
    pub fn restore_state(
        &self,
        state: AutoCommit,
        head: AutoCommit,
        source: WorkspaceChangeSource,
    ) -> Result<(), BackupError> {
        Ok(self.store.restore(state, Some(head), source)?)
    }

    /// What `restore_state` would change here.
    pub fn preview(
        &self,
        state: AutoCommit,
        head: AutoCommit,
    ) -> Result<RestoreChanges, BackupError> {
        Ok(self.store.preview_restore(state, Some(head))?)
    }

    pub fn export(&self) -> Result<String, BackupError> {
        Ok(serde_json::to_string_pretty(&self.snapshot()?)?)
    }

    pub fn validate(document: &Value) -> Result<(), BackupError> {
        Ok(app_rules::workspace::backup::validate_sync_document(document)
            .map_err(DataError::from)?)
    }

    /// Makes a backup file this device's newest edits (`DataStore::restore`).
    pub fn restore(
        &self,
        document: &Value,
        source: WorkspaceChangeSource,
    ) -> Result<(), BackupError> {
        Self::validate(document)?;
        let state = old_copy::convert(document).map_err(DataError::from)?;
        Ok(self.store.restore(state, None, source)?)
    }

    pub fn device_id(&self) -> Result<String, BackupError> {
        self.store.load_fields(&[])?["deviceId"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| BackupError::Invalid("Device id missing".into()))
    }

    pub fn write_scheduled(&self, directory: &Path) -> Result<PathBuf, BackupError> {
        let document = self.export()?;
        if document.len() > 32 * 1024 * 1024 {
            return Err(BackupError::TooLarge);
        }
        std::fs::create_dir_all(directory)?;
        let destination = directory.join("workspace-latest.json");
        app_infra::files::durable_replace(&destination, document.as_bytes())
            .map_err(|error| std::io::Error::other(app_infra::files::failure_text(&error)))?;
        Ok(destination)
    }
}

impl Coded for BackupError {
    fn code(&self) -> C {
        match self {
            BackupError::Data(e) => e.code(),
            BackupError::Invalid(_) | BackupError::Json(_) => C::Compatibility,
            BackupError::TooLarge => C::TooLarge,
            BackupError::Storage(_) => C::Storage,
        }
    }

    fn params(&self) -> std::collections::HashMap<String, String> {
        match self {
            Self::Data(error) => error.params(),
            _ => Default::default(),
        }
    }
}

#[cfg(test)]
#[path = "../tests/backup.rs"]
mod tests;
