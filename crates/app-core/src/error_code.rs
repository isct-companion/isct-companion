//! The one table that maps every public error of this crate to the stable code
//! shells receive for it.
//!
//! The rules and the school gateway map their own errors beside their types.

pub use app_rules::error::{Coded, CoreFailure, ErrorCode};

#[cfg(feature = "agent")]
use crate::agent::AgentError;
use crate::{
    catalog::CatalogError,
    course_query::FinderError,
    facade::{CredentialMutationError, ReadModelError},
    notification::NotificationContentError,
    ports::EventError,
    reset::ResetError,
    saved_secrets::{OwnerCheckError, SavedSecretError},
};
use ErrorCode as C;

macro_rules! coded {
    ($error:ty, |$this:ident| $body:expr) => {
        impl Coded for $error {
            fn code(&self) -> ErrorCode {
                let $this = self;
                $body
            }
        }
    };
}

// A failure anyone meets the same way everywhere (offline, timed out, this
// device's storage, cancelled, a malformed request) takes the shared code;
// only a failure the person acts on differently on this service gets an
// `exam-share-` code of its own.
coded!(crate::exam_share::ExamError, |e| {
    use crate::exam_share::ExamError as E;
    match e {
        E::Network => C::Network,
        E::Timeout => C::Timeout,
        E::Unavailable | E::Response => C::Unavailable,
        E::Storage => C::Storage,
        E::Cancelled => C::Cancelled,
        E::InvalidInput => C::InvalidInput,
        E::Unsupported => C::ExamShareUnsupported,
        E::SignedOut => C::ExamShareSignedOut,
        E::Expired => C::ExamShareExpired,
        E::Denied => C::ExamShareDenied,
        E::Consent => C::ExamShareConsent,
        E::Administrator => C::ExamShareAdministrator,
        E::EmailTaken => C::ExamShareEmailTaken,
        E::NotFound | E::SubjectNotFound => C::ExamShareNotFound,
        E::Rejected => C::ExamShareRejected,
        E::SharingBlocked => C::ExamShareSharingBlocked,
        E::Identity => C::ExamShareIdentity,
        E::AlreadyReported => C::ExamShareAlreadyReported,
        E::Quota => C::ExamShareQuota,
        E::UploadNoFiles => C::ExamShareUploadNoFiles,
        E::UploadSubject => C::ExamShareUploadSubject,
        E::UploadTeacher => C::ExamShareUploadTeacher,
        E::UploadYear => C::ExamShareUploadYear,
        E::UploadOccasion => C::ExamShareUploadOccasion,
        E::UploadOccasionNumber => C::ExamShareUploadOccasionNumber,
        E::UploadRole => C::ExamShareUploadRole,
        E::UploadNotFound => C::ExamShareUploadNotFound,
        E::UploadNoteLength => C::ExamShareUploadNoteLength,
        E::UploadFile => C::ExamShareUploadFile,
        E::UploadMixed => C::ExamShareUploadMixed,
        E::UploadSize => C::ExamShareUploadSize,
        E::UploadDuplicate => C::ExamShareUploadDuplicate,
        E::UploadQuota => C::ExamShareUploadQuota,
        E::UploadPending | E::UploadInUse | E::UploadRegistered => C::ExamShareUploadPending,
    }
});

#[cfg(feature = "campus-map")]
coded!(crate::campus_map::CampusMapError, |e| {
    use crate::campus_map::CampusMapError as E;
    match e {
        E::Invalid(_) | E::Storage(_) => C::Storage,
        E::Unavailable | E::PhotoUnavailable => C::Unavailable,
        E::PhotoInvalid(_) => C::InvalidInput,
        E::PhotoTooLarge => C::TooLarge,
        E::Network(_) => C::Network,
        // A retired key or a clock far off: this build needs an update.
        E::PhotoRefused(401 | 426) => C::Compatibility,
        E::PhotoRefused(413) => C::TooLarge,
        E::PhotoRefused(429) => C::Busy,
        // Outside Japan (the inbox answers only Japanese IPs), or the inbox
        // is down.
        E::PhotoRefused(_) => C::Unavailable,
    }
});

coded!(FinderError, |e| match e {
    FinderError::InvalidInput(_) => C::InvalidInput,
    FinderError::Schedule(e) => e.code(),
    FinderError::Data(e) => e.code(),
    FinderError::Compatibility(_) => C::Compatibility,
});
coded!(CatalogError, |e| match e {
    CatalogError::Data(e) => e.code(),
    CatalogError::Json(_) => C::Compatibility,
    CatalogError::InvalidInput(_) => C::InvalidInput,
});
coded!(ReadModelError, |e| match e {
    ReadModelError::Data(e) => e.code(),
    ReadModelError::Schedule(e) => e.code(),
    ReadModelError::Finder(e) => e.code(),
    ReadModelError::Catalog(e) => e.code(),
    ReadModelError::InvalidInput(_) => C::InvalidInput,
});
coded!(EventError, |_e| C::Callback);
coded!(OwnerCheckError, |e| match e {
    OwnerCheckError::Cancelled => C::Cancelled,
    OwnerCheckError::NoDeviceLock => C::DeviceLockMissing,
    OwnerCheckError::Failed(_) => C::DeviceCheckFailed,
});
coded!(SavedSecretError, |e| match e {
    SavedSecretError::Check(e) => e.code(),
    SavedSecretError::School(e) => e.code(),
    SavedSecretError::Vault(e) => e.code(),
    SavedSecretError::Task(e) => e.code(),
    SavedSecretError::Missing => C::InvalidInput,
});
coded!(CredentialMutationError, |e| match e {
    CredentialMutationError::Auth(e) => e.code(),
    CredentialMutationError::Browser(e) => e.code(),
});
coded!(NotificationContentError, |_e| C::TooLarge);
coded!(ResetError, |e| match e {
    ResetError::Busy => C::ResetBusy,
    ResetError::Cloud(error) => error.code(),
    ResetError::Unsupported(_) => C::ResetUnsupported,
    ResetError::Storage(_) => C::Storage,
    ResetError::Credentials(_) => C::ResetCredentials,
    ResetError::Files(_) => C::ResetFiles,
    ResetError::Stopped => C::ResetStopped,
});
/// A Matrix scan's failure with its code: the scanner knows no codes, as the
/// tools stand apart from Core.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct MatrixFailure(#[from] pub tool_matrix::MatrixScanError);
coded!(MatrixFailure, |e| {
    use tool_matrix::MatrixScanError as E;
    match &e.0 {
        E::Ended => C::MatrixScanEnded,
        E::InvalidFrame(_) => C::InvalidInput,
        E::Unreadable(_) => C::MatrixUnreadable,
        E::Unavailable => C::Unavailable,
        E::Backend(_) => C::Internal,
    }
});
#[cfg(feature = "agent")]
coded!(AgentError, |e| match e {
    AgentError::Disabled => C::AgentDisabled,
    AgentError::UnknownTool | AgentError::InvalidInput(_) => C::InvalidInput,
    AgentError::Conflict(_) => C::Conflict,
    AgentError::Compatibility(_) => C::Compatibility,
    AgentError::Storage(_) => C::Storage,
    AgentError::Unavailable(_) => C::Unavailable,
    AgentError::Diagnostics(e) => e.code(),
    AgentError::Submission(e) => e.code(),
});

#[cfg(feature = "agent")]
impl Coded for crate::submissions::SubmissionError {
    fn code(&self) -> ErrorCode {
        use crate::submissions::SubmissionError as E;
        match self {
            E::Workspace(e) => e.code(),
            E::HandIn(e) => e.code(),
            E::Storage(_) => C::Storage,
            E::Input(_) => C::InvalidInput,
            E::Transport(e) => e.code(),
            E::Unsupported(_) => C::SubmissionUnsupported,
            E::Limit(_) => C::SubmissionLimit,
            E::RemoteNotEmpty { .. } => C::SubmissionRemoteNotEmpty,
            E::NothingToRemove => C::SubmissionNothingToRemove,
            E::RemoteConflict => C::SubmissionRemoteConflict,
            E::FilesChanged => C::SubmissionFilesChanged,
            E::ConfirmationMismatch(_) => C::SubmissionConfirmationMismatch,
            E::Expired => C::SubmissionExpired,
            E::InProgress => C::SubmissionInProgress,
            E::OutcomeUnknown => C::SubmissionOutcomeUnknown,
            E::WritesDisabled => C::LmsWritesDisabled,
            E::IdentityChanged => C::SubmissionIdentityChanged,
            E::UnsupportedLedger { .. } => C::Compatibility,
        }
    }
}

#[cfg(test)]
#[path = "tests/error_code.rs"]
mod tests;
