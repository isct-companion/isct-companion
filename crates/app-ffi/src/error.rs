use crate::types::ErrorCode;
pub use app_core::error_code::CoreFailure;
use app_core::error_code::{Coded, MatrixFailure};
use std::collections::HashMap;

/// What every failure is on both sides of the SDK: a stable code, the values
/// its copy `error.<code>` interpolates, and diagnostic text that is logged
/// and never shown.
#[uniffi::remote(Record)]
pub struct CoreFailure {
    pub code: ErrorCode,
    pub params: HashMap<String, String>,
    pub detail: String,
}

/// A failure across the SDK boundary, in either direction. UniFFI errors are
/// enums, so the one shape sits in the one variant; shells react to its code.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
pub enum SdkError {
    #[error("{failure}")]
    Failed { failure: CoreFailure },
}

impl SdkError {
    /// A failure raised at this boundary itself.
    pub(crate) fn new(code: ErrorCode, detail: impl ToString) -> Self {
        Self::Failed {
            failure: CoreFailure::new(code, detail.to_string()).logged(),
        }
    }

    pub(crate) fn closed() -> Self {
        Self::new(ErrorCode::Stopped, "The session is closed.")
    }

    pub(crate) fn failure(self) -> CoreFailure {
        let Self::Failed { failure } = self;
        failure
    }
}

/// The SDK failure for a Core error, its cause logged here once.
pub(crate) fn coded(error: &(impl Coded + ?Sized)) -> SdkError {
    SdkError::Failed {
        failure: CoreFailure::report(error),
    }
}

/// The key of a code's copy in the shared locale catalogs.
#[uniffi::export]
pub fn error_copy_key(code: ErrorCode) -> String {
    format!("error.{}", code.name())
}

macro_rules! from_coded {
    ($($error:ty),* $(,)?) => {
        $(impl From<$error> for SdkError {
            fn from(e: $error) -> Self {
                coded(&e)
            }
        })*
    };
}

from_coded!(
    app_core::backup::BackupError,
    app_core::cloud_credentials::CredentialBackupError,
    app_core::cloud_sync::document::DocumentError,
    app_core::course_materials::MaterialError,
    app_core::diagnostics::DiagnosticsError,
    app_core::exam_share::ExamError,
    app_core::schedule::ReminderError,
    app_core::schedule::ScheduleError,
    app_core::facade::CredentialMutationError,
    app_core::storage::StorageError,
    app_core::runtime::RuntimeError,
    app_core::app_updates::AppUpdateError,
    app_core::data::DataError,
    app_core::downloads::FetchError,
    app_core::runtime_tasks::RuntimeTaskError,
    app_core::facade::ReadModelError,
    app_core::school_auth::SchoolAuthError,
    app_core::school_auth::OtpImportError,
    app_core::school_browser::SchoolBrowserError,
    app_core::school_browser::SubmissionError,
    app_core::saved_secrets::SavedSecretError,
    app_core::catalog::CatalogError,
    app_core::reference_refresh::ReferenceError,
    app_core::cloud_sync::CloudSyncError,
    app_core::reset::ResetError,
);

#[cfg(feature = "campus-map")]
from_coded!(app_core::campus_map::CampusMapError);

impl From<app_core::matrix_scan::MatrixScanError> for SdkError {
    fn from(e: app_core::matrix_scan::MatrixScanError) -> Self {
        coded(&MatrixFailure(e))
    }
}

impl From<uniffi::UnexpectedUniFFICallbackError> for SdkError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::new(ErrorCode::Callback, e)
    }
}
