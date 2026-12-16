/// A failure across the SDK boundary. When Core raised it, `detail` is its
/// stable `ErrorCode` name (e.g. `note-too-large`): shells show the copy
/// `error.<detail>` from the shared locale catalogs, and the variant says how
/// to react. Failures shells raise into Core carry free text, which Core
/// only logs.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
pub enum SdkError {
    #[error("Invalid input: {detail}")]
    InvalidInput { detail: String },
    #[error("Revision conflict: {detail}")]
    Conflict { detail: String },
    #[error("Storage failure: {detail}")]
    Storage { detail: String },
    #[error("Unsupported stored data: {detail}")]
    Compatibility { detail: String },
    #[error("Authentication required: {detail}")]
    Authentication { detail: String },
    #[error("School service under maintenance: {detail}")]
    Maintenance { detail: String },
    #[error("Network failure: {detail}")]
    Network { detail: String },
    #[error("Operation timed out: {detail}")]
    Timeout { detail: String },
    #[error("Capability unavailable: {detail}")]
    Unavailable { detail: String },
    #[error("Capability busy: {detail}")]
    Busy { detail: String },
    #[error("Platform callback failed: {detail}")]
    Callback { detail: String },
    #[error("Operation cancelled")]
    Cancelled,
    #[error("Session is closed")]
    Closed,
    #[error("Internal worker failed: {detail}")]
    Internal { detail: String },
}
use app_core::error_code::{Coded, ErrorCode as C};

/// The SDK failure for a Core error: its code as `detail`, under the variant
/// a shell reacts to.
pub(crate) fn coded(error: &(impl Coded + ?Sized)) -> SdkError {
    let code = error.code();
    let detail = code.name().to_owned();
    match code {
        C::Conflict
        | C::CloudConflict
        | C::CloudConflictExhausted
        | C::SubmissionRemoteConflict
        | C::SubmissionFilesChanged
        | C::SubmissionExpired
        | C::SubmissionMismatch
        | C::SubmissionIdentityChanged => SdkError::Conflict { detail },
        C::Storage
        | C::WriteDenied
        | C::VaultUnavailable
        | C::DeviceCheckFailed
        | C::SignOutIncomplete
        | C::WebSignOutIncomplete
        | C::ResetCredentials
        | C::ResetFiles => SdkError::Storage { detail },
        C::Compatibility | C::CloudFormat | C::CloudVersionMissing => {
            SdkError::Compatibility { detail }
        }
        C::SignInRequired
        | C::ExamShareSignedOut
        | C::ExamShareExpired
        | C::ExamShareDenied
        | C::ExamShareConsent
        | C::ExamShareAdministrator
        | C::ExamShareIdentity => SdkError::Authentication { detail },
        C::SchoolMaintenance => SdkError::Maintenance { detail },
        C::Network | C::Offline | C::HostPaused => SdkError::Network { detail },
        C::Timeout | C::CloudRetrying => SdkError::Timeout { detail },
        C::Busy
        | C::ResetBusy
        | C::SubmissionInProgress
        | C::SubmissionOutcomeUnknown
        | C::DataFolderInUse => SdkError::Busy { detail },
        C::Cancelled | C::ResetStopped => SdkError::Cancelled,
        C::Stopped => SdkError::Closed,
        C::Callback => SdkError::Callback { detail },
        C::Internal => SdkError::Internal { detail },
        C::Unavailable
        | C::DeviceLockMissing
        | C::ExamShareUnsupported
        | C::ExamShareNotFound
        | C::ExamShareRejected
        | C::ExamShareSharingBlocked
        | C::ExamShareEmailTaken
        | C::ExamShareAlreadyReported
        | C::ExamShareQuota
        | C::ExamShareUploadDuplicate
        | C::ExamShareUploadQuota
        | C::ExamShareUploadPending
        | C::Platform
        | C::LogsUnavailable
        | C::SchoolSiteChanged
        | C::ResetUnsupported
        | C::MatrixScanEnded
        | C::AgentDisabled
        | C::LmsWritesDisabled
        | C::SubmissionUnsupported
        | C::ExamUnavailable => SdkError::Unavailable { detail },
        C::InvalidInput
        | C::CourseClash
        | C::ExamShareUploadNoFiles
        | C::ExamShareUploadSubject
        | C::ExamShareUploadTeacher
        | C::ExamShareUploadYear
        | C::ExamShareUploadOccasion
        | C::ExamShareUploadOccasionNumber
        | C::ExamShareUploadRole
        | C::ExamShareUploadNotFound
        | C::ExamShareUploadNoteLength
        | C::ExamShareUploadFile
        | C::ExamShareUploadMixed
        | C::ExamShareUploadSize
        | C::TooLarge
        | C::NoteTooLarge
        | C::StudyAdmissionTerm
        | C::StudyEntryGrade
        | C::StudyDuplicateTerm
        | C::SubscriptionInvalid
        | C::CloudPasswordLength
        | C::CloudPasswordWrong
        | C::CloudCredentialFile
        | C::CloudCredentialMissing
        | C::CloudTooLarge
        | C::OtpImportInvalid
        | C::OtpImportMultiple
        | C::OtpImportUnsupported
        | C::MatrixUnreadable
        | C::GuideTooManyCourses
        | C::LmsNotEnrolled
        | C::WorkspaceFolderMissing
        | C::HandInFilesOnly
        | C::HandInUnavailable
        | C::HandInEmpty
        | C::HandInNeedsZip
        | C::HandInTooLarge
        | C::SubmissionLimit
        | C::SubmissionRemoteNotEmpty
        | C::SubmissionNothingToRemove
        | C::SubmissionConfirmationMismatch
        | C::SubmissionRejected => SdkError::InvalidInput { detail },
    }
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
    app_core::exam_share::ExamError,
    app_core::schedule::ReminderError,
    app_core::schedule::ScheduleError,
    app_core::facade::CredentialMutationError,
    app_core::runtime::RuntimeError,
    app_core::data::DataError,
    app_core::runtime_tasks::RuntimeTaskError,
    app_core::facade::ReadModelError,
    app_core::school_auth::SchoolAuthError,
    app_core::school_browser::SchoolBrowserError,
    app_core::saved_secrets::SavedSecretError,
    app_core::catalog::CatalogError,
    app_core::reference_refresh::ReferenceError,
    app_core::cloud_sync::CloudSyncError,
    app_core::reset::ResetError,
);

#[cfg(feature = "campus-map")]
from_coded!(app_core::campus_map::CampusMapError);

impl From<uniffi::UnexpectedUniFFICallbackError> for SdkError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Callback {
            detail: e.to_string(),
        }
    }
}
