//! The one table that maps every public error of this crate to the stable code
//! shells receive for it.
//!
//! The codes and the rules' own errors are `app_rules::error`'s. Errors
//! defined in `school_browser` are mapped here so that module stays untouched
//! by this table.
use std::collections::HashMap;

use app_rules::error::named;
pub use app_rules::error::{Coded, CoreFailure, ErrorCode};

#[cfg(feature = "agent")]
use crate::agent::AgentError;
use crate::{
    app_updates::AppUpdateError,
    backup::BackupError,
    catalog::CatalogError,
    cloud_credentials::{
        CredentialBackupError, CredentialDecryptionError, CredentialEncryptionError,
        PASSWORD_LENGTH,
    },
    cloud_sync::{document::DocumentError, CloudSyncError},
    course_materials::MaterialError,
    course_query::FinderError,
    data::DataError,
    diagnostics::DiagnosticsError,
    downloads::FetchError,
    facade::{CredentialMutationError, ReadModelError},
    kyomu_guide::GuideError,
    lms_ingest::IngestError,
    matrix_scan::MatrixScanError,
    net::NetError,
    notes::NoteError,
    notification::NotificationContentError,
    oauth::OAuthError,
    ports::{EventError, SecretError},
    reference_refresh::ReferenceError,
    reset::ResetError,
    runtime::RuntimeError,
    runtime_tasks::RuntimeTaskError,
    saved_secrets::{OwnerCheckError, SavedSecretError},
    schedule::{NotificationSinkError, ReminderError},
    scheduler::SchedulerError,
    school_auth::{OtpImportError, SchoolAuthError},
    school_browser::{BrowserError, SchoolBrowserError, SubmissionError},
    storage::StorageError,
    subscriptions::SubscriptionError,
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

impl Coded for DataError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::ExamUnavailable => C::ExamUnavailable,
            Self::InvalidInput(_) => C::InvalidInput,
            Self::Conflict(_) => C::Conflict,
            Self::Compatibility(_) => C::Compatibility,
            Self::Storage(_) => C::Storage,
            Self::StudyProfile(error) => error.code(),
            Self::Open(error) => error.code(),
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::StudyProfile(error) => error.params(),
            _ => HashMap::new(),
        }
    }
}
coded!(crate::data::StoreOpenError, |e| {
    use crate::data::StoreOpenError as E;
    match e {
        E::DirectoryInUse => C::DataFolderInUse,
        E::UnsupportedFormat { .. } => C::Compatibility,
        E::RecoveryRequired { .. } | E::Io(_) => C::Storage,
    }
});
#[cfg(feature = "desktop-workspaces")]
coded!(crate::workspaces::WorkspaceError, |e| {
    use crate::workspaces::WorkspaceError as E;
    match e {
        E::Input(_) => C::InvalidInput,
        E::Storage(_) | E::Archive(_) => C::Storage,
        E::Missing => C::WorkspaceFolderMissing,
    }
});
#[cfg(feature = "desktop-workspaces")]
coded!(crate::workspaces::HandInError, |e| {
    use crate::workspaces::HandInError as E;
    match e {
        E::Workspace(e) => e.code(),
        E::Unavailable => C::HandInUnavailable,
        E::FilesOnly => C::HandInFilesOnly,
        E::Empty => C::HandInEmpty,
        E::NeedsZip => C::HandInNeedsZip,
        E::TooLarge => C::HandInTooLarge,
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
coded!(RuntimeTaskError, |e| match e {
    RuntimeTaskError::Stopped => C::Stopped,
    RuntimeTaskError::Unavailable | RuntimeTaskError::Panicked => C::Internal,
    RuntimeTaskError::Interrupted => C::Cancelled,
});
coded!(RuntimeError, |e| match e {
    RuntimeError::Task(e) => e.code(),
    RuntimeError::CloudAlreadyAttached => C::Internal,
    RuntimeError::NoExporter => C::Unavailable,
});
impl Coded for CloudSyncError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Storage(_) => C::Storage,
            Self::Compatibility(_) | Self::NewerFormat(_) | Self::OlderFormat => C::CloudFormat,
            Self::Document(error) => error.code(),
            Self::NoCopy => C::CloudCopyMissing,
            Self::UnsupportedProvider => C::Unavailable,
            Self::Interrupted | Self::Task(_) | Self::StorageTask(_) => C::CloudRetrying,
            Self::Stopped => C::Stopped,
            Self::Cancelled => C::Cancelled,
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::Document(error) => error.params(),
            _ => HashMap::new(),
        }
    }
}
impl Coded for DocumentError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidJson
            | Self::InvalidFormat
            | Self::NewerFormat { .. }
            | Self::RevisionExhausted => C::CloudFormat,
            Self::Conflict => C::Conflict,
            Self::ConflictExhausted => C::CloudConflictExhausted,
            Self::VersionMissing => C::CloudVersionMissing,
            Self::TooLarge => C::CloudTooLarge,
            Self::Failed(failure) => failure.code,
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::Failed(failure) => failure.params.clone(),
            _ => HashMap::new(),
        }
    }
}
coded!(OAuthError, |e| match e {
    OAuthError::Cancelled => C::Cancelled,
    OAuthError::Timeout => C::Timeout,
    OAuthError::Busy => C::Busy,
    OAuthError::Request => C::Network,
    OAuthError::Browser => C::Callback,
    OAuthError::Configuration | OAuthError::Response | OAuthError::Rejected { .. } =>
        C::Unavailable,
    OAuthError::Random | OAuthError::Callback | OAuthError::State | OAuthError::Loopback =>
        C::Internal,
});
impl Coded for CredentialEncryptionError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidPassword => C::CloudPasswordLength,
            _ => C::Internal,
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::InvalidPassword => named([
                ("min", PASSWORD_LENGTH.min.to_string()),
                ("max", PASSWORD_LENGTH.max.to_string()),
            ]),
            _ => HashMap::new(),
        }
    }
}
coded!(CredentialDecryptionError, |e| match e {
    CredentialDecryptionError::InvalidPassword | CredentialDecryptionError::Authentication =>
        C::CloudPasswordWrong,
    CredentialDecryptionError::Setup => C::Internal,
    _ => C::CloudCredentialFile,
});
impl Coded for CredentialBackupError {
    fn code(&self) -> ErrorCode {
        self.inner()
            .map_or(C::CloudCredentialMissing, |inner| inner.code())
    }

    fn params(&self) -> HashMap<String, String> {
        self.inner().map(|inner| inner.params()).unwrap_or_default()
    }
}
impl CredentialBackupError {
    fn inner(&self) -> Option<&dyn Coded> {
        Some(match self {
            Self::Encryption(e) => e,
            Self::Decryption(e) => e,
            Self::Cloud(e) => e,
            Self::Vault(e) => e,
            Self::School(e) => e,
            Self::Missing => return None,
        })
    }
}
coded!(SecretError, |e| match e {
    SecretError::Callback(_) => C::Callback,
    SecretError::InvalidAccount | SecretError::InvalidPayload => C::Internal,
    SecretError::Access(_) => C::VaultUnavailable,
});
coded!(EventError, |_e| C::Callback);
coded!(NotificationSinkError, |_e| C::Callback);
coded!(SchoolAuthError, |e| match e {
    SchoolAuthError::InvalidInput(_) => C::InvalidInput,
    SchoolAuthError::Vault(e) => e.code(),
    SchoolAuthError::Compatibility(_) => C::Compatibility,
    SchoolAuthError::Storage(_) => C::Storage,
    SchoolAuthError::SignOutIncomplete(_) => C::SignOutIncomplete,
});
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
coded!(OtpImportError, |e| match e {
    OtpImportError::Invalid => C::OtpImportInvalid,
    OtpImportError::MultiplePages => C::OtpImportMultiple,
    OtpImportError::Unsupported => C::OtpImportUnsupported,
});
coded!(SchoolBrowserError, |e| match e {
    SchoolBrowserError::InvalidInput(_) => C::InvalidInput,
    SchoolBrowserError::Platform(_) => C::Platform,
    SchoolBrowserError::Storage(_) => C::Storage,
    // Said where to finish it: the web page shows it, not Settings.
    SchoolBrowserError::SignOutIncomplete => C::WebSignOutIncomplete,
    SchoolBrowserError::Stopped => C::Stopped,
});
coded!(BrowserError, |e| match e {
    BrowserError::Unavailable(_) => C::Unavailable,
    BrowserError::Dispatch(_) => C::Platform,
    BrowserError::Stopped => C::Stopped,
});
coded!(SubmissionError, |e| match e {
    SubmissionError::InvalidInput(_) => C::InvalidInput,
    SubmissionError::Storage(_) => C::Storage,
    SubmissionError::Browser(_) => C::Platform,
    SubmissionError::AssignmentUnavailable => C::HandInUnavailable,
    SubmissionError::FilesOnly => C::HandInFilesOnly,
    SubmissionError::TooLarge => C::HandInTooLarge,
    #[cfg(feature = "desktop-workspaces")]
    SubmissionError::WorkspaceMissing => C::WorkspaceFolderMissing,
});
coded!(CredentialMutationError, |e| match e {
    CredentialMutationError::Auth(e) => e.code(),
    CredentialMutationError::Browser(e) => e.code(),
});
coded!(NetError, |e| match e {
    NetError::Offline => C::Offline,
    NetError::Dns | NetError::Tls(_) | NetError::Connect(_) | NetError::Http(_) => C::Network,
    NetError::Stalled | NetError::Deadline => C::Timeout,
    NetError::TooLarge => C::TooLarge,
    NetError::HostPaused { .. } => C::HostPaused,
    NetError::SignInRequired => C::SignInRequired,
    NetError::Cancelled => C::Cancelled,
    NetError::Invalid(_) => C::InvalidInput,
});
coded!(FetchError, |e| match e {
    FetchError::Login => C::SignInRequired,
    FetchError::Invalid => C::InvalidInput,
    FetchError::Network => C::Network,
    FetchError::Timeout => C::Timeout,
    FetchError::Cancelled => C::Cancelled,
    FetchError::WriteDenied => C::WriteDenied,
});
coded!(MaterialError, |e| match e {
    MaterialError::Input(_) => C::InvalidInput,
    MaterialError::Storage(_) => C::Storage,
    MaterialError::Denied(_) => C::WriteDenied,
});
coded!(StorageError, |e| match e {
    StorageError::Input(_) => C::InvalidInput,
    StorageError::Storage(_) => C::Storage,
    StorageError::Denied(_) => C::WriteDenied,
});
coded!(NoteError, |e| match e {
    NoteError::Input(_) => C::InvalidInput,
    NoteError::TooLarge => C::NoteTooLarge,
    NoteError::Storage(_) | NoteError::Lock => C::Storage,
});
coded!(BackupError, |e| match e {
    BackupError::Data(e) => e.code(),
    BackupError::Invalid(_) | BackupError::Json(_) => C::Compatibility,
    BackupError::TooLarge => C::TooLarge,
    BackupError::Storage(_) => C::Storage,
});
coded!(IngestError, |e| match e {
    IngestError::InvalidPayload(_) => C::SchoolSiteChanged,
    IngestError::Storage(_) => C::Storage,
    IngestError::NotEnrolled(_) => C::LmsNotEnrolled,
});
coded!(NotificationContentError, |_e| C::TooLarge);
coded!(DiagnosticsError, |e| match e {
    DiagnosticsError::Unavailable => C::LogsUnavailable,
    DiagnosticsError::AlreadyConfigured => C::Internal,
});
coded!(SubscriptionError, |e| match e {
    SubscriptionError::Validation(_) | SubscriptionError::NotPublished(_) => {
        C::SubscriptionInvalid
    }
    SubscriptionError::Network(_) => C::Network,
    SubscriptionError::Storage(_) => C::Storage,
});
coded!(ResetError, |e| match e {
    ResetError::Busy => C::ResetBusy,
    ResetError::Cloud(error) => error.code(),
    ResetError::Unsupported(_) => C::ResetUnsupported,
    ResetError::Storage(_) => C::Storage,
    ResetError::Credentials(_) => C::ResetCredentials,
    ResetError::Files(_) => C::ResetFiles,
    ResetError::Stopped => C::ResetStopped,
});
coded!(AppUpdateError, |e| match e {
    AppUpdateError::Version(_) => C::Compatibility,
    AppUpdateError::Network(_) => C::Network,
    AppUpdateError::Storage(error) => error.code(),
    AppUpdateError::NotStarted => C::Unavailable,
});
coded!(SchedulerError, |e| match e {
    SchedulerError::InvalidTask(_) => C::InvalidInput,
    SchedulerError::Storage(e) => e.code(),
    SchedulerError::Export(e) => e.code(),
    SchedulerError::Stopped(_) => C::Internal,
});
coded!(ReferenceError, |e| match e {
    ReferenceError::InvalidInput(_) => C::InvalidInput,
    ReferenceError::Network(_) => C::Network,
    ReferenceError::Storage(_) => C::Storage,
    ReferenceError::Conflict(_) => C::Conflict,
    ReferenceError::Compatibility(_) => C::SchoolSiteChanged,
    ReferenceError::Cancelled | ReferenceError::Superseded => C::Cancelled,
});
coded!(ReminderError, |e| match e {
    ReminderError::Data(e) => e.code(),
    ReminderError::Storage(_) => C::Storage,
    ReminderError::Policy(e) => e.code(),
    ReminderError::Task(e) => e.code(),
    ReminderError::Delivery(e) => e.code(),
});
coded!(GuideError, |e| match e {
    GuideError::TooManyCourses => C::GuideTooManyCourses,
    GuideError::InvalidItem => C::InvalidInput,
});
coded!(MatrixScanError, |e| match e {
    MatrixScanError::Ended => C::MatrixScanEnded,
    MatrixScanError::InvalidFrame(_) => C::InvalidInput,
    MatrixScanError::Unreadable(_) => C::MatrixUnreadable,
    MatrixScanError::Unavailable => C::Unavailable,
    MatrixScanError::Backend(_) => C::Internal,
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
coded!(crate::submissions::TransportError, |e| {
    use crate::submissions::TransportError as E;
    match e {
        E::NotSent(_) | E::Uncertain(_) => C::Network,
        E::Rejected(_) => C::SubmissionRejected,
        E::SignInRequired => C::SignInRequired,
    }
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
