//! Why cloud sync failed, the code a reader gets for it, and how the errors
//! of what it uses become one.
use super::{document::DocumentError, state::FormatMismatch};
use app_infra::{oauth::OAuthError, tasks::RuntimeTaskError};
use app_local::backup::BackupError;
use app_rules::{
    error::{Coded, ErrorCode},
    workspace::backup::BACKUP_SCHEMA_VERSION,
};
use std::collections::HashMap;

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum CloudSyncError {
    #[error("{0}")]
    Storage(String),
    #[error("{0}")]
    Compatibility(String),
    /// A newer build wrote the cloud copy. Retrying cannot help, so the
    /// provider waits until this app is updated (`ProviderState::blocked`).
    #[error("The cloud copy was saved by a newer version of the app (backup format {}; this one uses {}). Update the app to sync.", .0.found, .0.supported)]
    NewerFormat(FormatMismatch),
    /// An older build wrote the cloud copy; the sync replaces it at once
    /// (`CloudWorkspaceFile::outdated`). Never left as a result.
    #[error("The cloud copy was written by an older version of the app.")]
    OlderFormat,
    /// The provider's read or write failed.
    #[error(transparent)]
    Document(DocumentError),
    /// A pull the person asked for found no copy on that cloud.
    #[error("No cloud copy exists yet.")]
    NoCopy,
    #[error("This build does not sync with that cloud.")]
    UnsupportedProvider,
    #[error("Sync interrupted or timed out; the saved task will retry.")]
    Interrupted,
    #[error("Sign-in was cancelled.")]
    Cancelled,
    #[error("The cloud sync service has stopped.")]
    Stopped,
    #[error("Cloud sync worker failed; the saved task will retry.")]
    Task(#[source] RuntimeTaskError),
    #[error("Cloud storage worker failed; the saved task will retry.")]
    StorageTask(#[source] RuntimeTaskError),
}

impl Coded for CloudSyncError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Storage(_) => ErrorCode::Storage,
            Self::Compatibility(_) | Self::NewerFormat(_) | Self::OlderFormat => {
                ErrorCode::CloudFormat
            }
            Self::Document(error) => error.code(),
            Self::NoCopy => ErrorCode::CloudCopyMissing,
            Self::UnsupportedProvider => ErrorCode::Unavailable,
            Self::Interrupted | Self::Task(_) | Self::StorageTask(_) => ErrorCode::CloudRetrying,
            Self::Stopped => ErrorCode::Stopped,
            Self::Cancelled => ErrorCode::Cancelled,
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::Document(error) => error.params(),
            _ => HashMap::new(),
        }
    }
}

/// A sign-in the person closed is no failure of the provider.
impl From<OAuthError> for CloudSyncError {
    fn from(error: OAuthError) -> Self {
        match error {
            OAuthError::Cancelled => Self::Cancelled,
            error => Self::Document(error.into()),
        }
    }
}

impl From<DocumentError> for CloudSyncError {
    fn from(error: DocumentError) -> Self {
        match error {
            DocumentError::NewerFormat { found } => Self::NewerFormat(FormatMismatch {
                found,
                supported: BACKUP_SCHEMA_VERSION,
            }),
            error => Self::Document(error),
        }
    }
}

impl From<RuntimeTaskError> for CloudSyncError {
    fn from(error: RuntimeTaskError) -> Self {
        match error {
            RuntimeTaskError::Stopped => Self::Stopped,
            other => Self::Task(other),
        }
    }
}

pub(super) fn backup_storage(error: BackupError) -> CloudSyncError {
    CloudSyncError::Storage(error.to_string())
}

pub(super) fn backup_compatibility(error: BackupError) -> CloudSyncError {
    CloudSyncError::Compatibility(error.to_string())
}
