//! Exports and restores the store's user records, leaving cloud transport to callers.
use crate::store::{DataError, DataStore, RestoreChanges, WorkspaceChangeSource};
use app_rules::error::{Coded, ErrorCode as C};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error(transparent)]
    Data(#[from] DataError),
    #[error("{0}")]
    Invalid(String),
    #[error("scheduled export exceeds the 32 MiB safety limit")]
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

    pub fn export(&self) -> Result<String, BackupError> {
        Ok(serde_json::to_string_pretty(&self.snapshot()?)?)
    }

    pub fn validate(document: &Value) -> Result<(), BackupError> {
        Ok(
            app_rules::workspace::backup::validate_sync_document(document)
                .map_err(DataError::from)?,
        )
    }

    /// Merges another copy record by record. The sync journal records
    /// pending_apply before entering this operation, so it can be replayed.
    pub fn apply(
        &self,
        document: &Value,
        source: WorkspaceChangeSource,
    ) -> Result<(), BackupError> {
        Self::validate(document)?;
        Ok(self.store.merge_cloud_data(document, source)?)
    }

    /// Makes `document` this device's newest edits (`DataStore::restore_records`).
    pub fn restore(
        &self,
        document: &Value,
        source: WorkspaceChangeSource,
    ) -> Result<(), BackupError> {
        Self::validate(document)?;
        Ok(self.store.restore_records(document, source)?)
    }

    /// A history restore has observed the provider's current records. Merge
    /// and restore together so both use the device's latest committed edits.
    pub fn restore_from_head(
        &self,
        selected: &Value,
        head: &Value,
        source: WorkspaceChangeSource,
    ) -> Result<(), BackupError> {
        Self::validate(selected)?;
        Self::validate(head)?;
        Ok(self
            .store
            .restore_records_with_head(selected, Some(head), source)?)
    }

    /// What `restore`, or `restore_from_head` with a head, would change on this
    /// device.
    pub fn preview(
        &self,
        selected: &Value,
        head: Option<&Value>,
    ) -> Result<RestoreChanges, BackupError> {
        Self::validate(selected)?;
        if let Some(head) = head {
            Self::validate(head)?;
        }
        Ok(self.store.preview_restore(selected, head)?)
    }

    /// Makes only what `edited` changed of `original`, the export it was made
    /// from. Nothing is written when this device changed the same since.
    pub fn apply_edited(
        &self,
        original: &Value,
        edited: &Value,
        source: WorkspaceChangeSource,
    ) -> Result<(), BackupError> {
        Self::validate(original)?;
        Self::validate(edited)?;
        Ok(self.store.apply_edited(original, edited, source)?)
    }

    /// What `apply_edited` would change on this device.
    pub fn preview_edited(
        &self,
        original: &Value,
        edited: &Value,
    ) -> Result<RestoreChanges, BackupError> {
        Self::validate(original)?;
        Self::validate(edited)?;
        Ok(self.store.preview_edited(original, edited)?)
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
