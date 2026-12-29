use crate::types::ErrorCode;
pub use app_core::error::CoreFailure;
use app_core::error::{Coded, MatrixFailure};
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
    app_core::store::BackupError,
    app_core::cloud::CredentialBackupError,
    app_core::ports::DocumentError,
    app_core::process::diagnostics::DiagnosticsError,
    app_core::exam_share::ExamError,
    app_core::ports::ReminderError,
    app_core::views::RuleError,
    app_core::school::CredentialMutationError,
    app_core::files::StorageError,
    app_core::process::RuntimeError,
    app_core::updates::AppUpdateError,
    app_core::store::DataError,
    app_core::school::FetchError,
    app_core::process::RuntimeTaskError,
    app_core::views::ReadModelError,
    app_core::school::SchoolAuthError,
    app_core::school::OtpImportError,
    app_core::school::SchoolBrowserError,
    app_core::hand_in::SubmissionError,
    app_core::saved_secrets::SavedSecretError,
    app_core::sync::ReferenceError,
    app_core::cloud::CloudSyncError,
    app_core::reset::ResetError,
    app_core::identity::IdentityError,
    app_core::course_reviews::ReviewError,
);

#[cfg(feature = "campus-map")]
from_coded!(app_core::campus_map::CampusMapError);

impl From<app_core::error::MatrixScanError> for SdkError {
    fn from(e: app_core::error::MatrixScanError) -> Self {
        coded(&MatrixFailure(e))
    }
}

impl From<uniffi::UnexpectedUniFFICallbackError> for SdkError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::new(ErrorCode::Callback, e)
    }
}
