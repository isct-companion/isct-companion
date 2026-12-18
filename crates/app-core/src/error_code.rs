//! The stable codes shells receive for a failure, and the one table that
//! maps every public Core error to one.
//!
//! Core never hands a shell text to show: a shell looks the code up as
//! `error.<code>` in the shared `resources/locales` catalogs. The error's
//! `Display` text stays for logs and bug reports. Several variants share a
//! code when a person would act on them the same way. Errors defined in
//! `school_browser` are mapped here so that module stays untouched by this
//! table.
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

macro_rules! codes {
    ($($variant:ident => $name:literal,)*) => {
        /// A stable failure code. Names never change once shipped; a new
        /// failure a person acts on differently gets a new code.
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS))]
        #[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
        pub enum ErrorCode {
            $(#[serde(rename = $name)] $variant,)*
        }

        impl ErrorCode {
            #[cfg(test)]
            pub(crate) const ALL: &'static [Self] = &[$(Self::$variant,)*];

            /// The code shells receive, e.g. `note-too-large`.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }
        }
    };
}

codes! {
    InvalidInput => "invalid-input",
    ExamUnavailable => "exam-unavailable",
    Conflict => "conflict",
    Storage => "storage",
    Compatibility => "compatibility",
    Network => "network",
    Offline => "offline",
    Timeout => "timeout",
    Cancelled => "cancelled",
    Stopped => "stopped",
    Busy => "busy",
    Unavailable => "unavailable",
    Internal => "internal",
    Platform => "platform",
    Callback => "callback",
    WriteDenied => "write-denied",
    TooLarge => "too-large",
    VaultUnavailable => "vault-unavailable",
    DeviceLockMissing => "device-lock-missing",
    DeviceCheckFailed => "device-check-failed",
    SignOutIncomplete => "sign-out-incomplete",
    WebSignOutIncomplete => "web-sign-out-incomplete",
    SignInRequired => "sign-in-required",
    SchoolSiteChanged => "school-site-changed",
    HostPaused => "host-paused",
    WorkspaceFolderMissing => "workspace-folder-missing",
    HandInFilesOnly => "hand-in-files-only",
    HandInUnavailable => "hand-in-unavailable",
    HandInEmpty => "hand-in-empty",
    HandInNeedsZip => "hand-in-needs-zip",
    HandInTooLarge => "hand-in-too-large",
    NoteTooLarge => "note-too-large",
    StudyAdmissionTerm => "study-admission-term",
    StudyEntryGrade => "study-entry-grade",
    StudyDuplicateTerm => "study-duplicate-term",
    SubscriptionInvalid => "subscription-invalid",
    CloudPasswordLength => "cloud-password-length",
    CloudPasswordWrong => "cloud-password-wrong",
    CloudCredentialFile => "cloud-credential-file",
    CloudCredentialMissing => "cloud-credential-missing",
    CloudConflictExhausted => "cloud-conflict-exhausted",
    CloudFormat => "cloud-format",
    CloudVersionMissing => "cloud-version-missing",
    CloudTooLarge => "cloud-too-large",
    CloudRetrying => "cloud-retrying",
    CloudCopyMissing => "cloud-copy-missing",
    DriveSignInRequired => "drive-sign-in-required",
    IcloudSignedOut => "icloud-signed-out",
    IcloudRestricted => "icloud-restricted",
    ResetBusy => "reset-busy",
    ResetUnsupported => "reset-unsupported",
    ResetCredentials => "reset-credentials",
    ResetFiles => "reset-files",
    ResetStopped => "reset-stopped",
    OtpImportInvalid => "otp-import-invalid",
    OtpImportMultiple => "otp-import-multiple",
    OtpImportUnsupported => "otp-import-unsupported",
    AgentDisabled => "agent-disabled",
    AgentPortInUse => "agent-port-in-use",
    CopyFailed => "copy-failed",
    ShareFailed => "share-failed",
    OpenFailed => "open-failed",
    UpdateFailed => "update-failed",
    WifiMissing => "wifi-missing",
    WifiJoinFailed => "wifi-join-failed",
    WifiStillClosed => "wifi-still-closed",
    PrinterReceiverFailed => "printer-receiver-failed",
    VpnHelperFailed => "vpn-helper-failed",
    MatrixScanEnded => "matrix-scan-ended",
    MatrixUnreadable => "matrix-unreadable",
    GuideTooManyCourses => "guide-too-many-courses",
    LogsUnavailable => "logs-unavailable",
    LmsNotEnrolled => "lms-not-enrolled",
    SubmissionUnsupported => "submission-unsupported",
    SubmissionLimit => "submission-limit",
    SubmissionRemoteNotEmpty => "submission-remote-not-empty",
    SubmissionNothingToRemove => "submission-nothing-to-remove",
    SubmissionRemoteConflict => "submission-remote-conflict",
    SubmissionFilesChanged => "submission-files-changed",
    SubmissionConfirmationMismatch => "submission-confirmation-mismatch",
    SubmissionExpired => "submission-expired",
    SubmissionInProgress => "submission-in-progress",
    SubmissionOutcomeUnknown => "submission-outcome-unknown",
    SubmissionRejected => "submission-rejected",
    SubmissionMismatch => "submission-mismatch",
    LmsWritesDisabled => "lms-writes-disabled",
    DataFolderInUse => "data-folder-in-use",
    SubmissionIdentityChanged => "submission-identity-changed",
    ExamShareUnsupported => "exam-share-unsupported",
    ExamShareSignedOut => "exam-share-signed-out",
    ExamShareExpired => "exam-share-expired",
    ExamShareDenied => "exam-share-denied",
    ExamShareConsent => "exam-share-consent",
    ExamShareAdministrator => "exam-share-administrator",
    ExamShareEmailTaken => "exam-share-email-taken",
    ExamShareNotFound => "exam-share-not-found",
    ExamShareRejected => "exam-share-rejected",
    ExamShareSharingBlocked => "exam-share-sharing-blocked",
    ExamShareIdentity => "exam-share-identity",
    ExamShareAlreadyReported => "exam-share-already-reported",
    ExamShareQuota => "exam-share-quota",
    ExamShareUploadNoFiles => "exam-share-upload-no-files",
    ExamShareUploadSubject => "exam-share-upload-subject",
    ExamShareUploadTeacher => "exam-share-upload-teacher",
    ExamShareUploadYear => "exam-share-upload-year",
    ExamShareUploadOccasion => "exam-share-upload-occasion",
    ExamShareUploadOccasionNumber => "exam-share-upload-occasion-number",
    ExamShareUploadRole => "exam-share-upload-role",
    ExamShareUploadNotFound => "exam-share-upload-not-found",
    ExamShareUploadNoteLength => "exam-share-upload-note-length",
    ExamShareUploadFile => "exam-share-upload-file",
    ExamShareUploadMixed => "exam-share-upload-mixed",
    ExamShareUploadSize => "exam-share-upload-size",
    ExamShareUploadDuplicate => "exam-share-upload-duplicate",
    ExamShareUploadQuota => "exam-share-upload-quota",
    ExamShareUploadPending => "exam-share-upload-pending",
    IdentitySignIn => "identity-sign-in",
    IdentityNotSchool => "identity-not-school",
    IdentityEnrolled => "identity-enrolled",
    IdentityReplacedRecently => "identity-replaced-recently",
    IdentityNotEnrolled => "identity-not-enrolled",
    IdentityPhrase => "identity-phrase",
    IdentityCertificate => "identity-certificate",
    IdentityClock => "identity-clock",
    IdentityPresent => "identity-present",
    ReviewsSuspended => "reviews-suspended",
    ReviewsQuota => "reviews-quota",
    ReviewsDailyLimit => "reviews-daily-limit",
    ReviewsReadingStopped => "reviews-reading-stopped",
    ReviewsUnknownSubject => "reviews-unknown-subject",
    ReviewsTerms => "reviews-terms",
}

/// A public Core error: the code a shell shows copy for, and the values
/// that copy interpolates.
pub trait Coded: std::fmt::Display {
    fn code(&self) -> ErrorCode;
    /// Named values for the copy, e.g. `{{term}}`. Never free text.
    fn params(&self) -> HashMap<String, String> {
        HashMap::new()
    }
}

fn named<const N: usize>(values: [(&str, String); N]) -> HashMap<String, String> {
    HashMap::from(values.map(|(name, value)| (name.to_owned(), value)))
}

/// What a shell receives for a failure. `detail` is the error's diagnostic
/// text for logs; shells never show it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CoreFailure {
    pub code: ErrorCode,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    #[cfg_attr(feature = "ts", ts(type = "Record<string, string> | undefined"))]
    pub params: HashMap<String, String>,
    pub detail: String,
}

impl CoreFailure {
    pub fn new(code: ErrorCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            params: HashMap::new(),
            detail: detail.into(),
        }
    }

    pub fn of(error: &(impl Coded + ?Sized)) -> Self {
        Self {
            code: error.code(),
            params: error.params(),
            detail: error.to_string(),
        }
    }

    /// The failure that leaves Core for a shell, with its cause in the log:
    /// the shell shows only the code's copy. Layers below pass the error on
    /// and do not log it again.
    pub fn report(error: &(impl Coded + ?Sized)) -> Self {
        Self::of(error).logged()
    }

    /// Logs a failure raised at the boundary itself. What the person asked
    /// to stop, or the app closing, is no fault to look for later.
    pub fn logged(self) -> Self {
        if !self.ended() {
            log::warn!(target: "app_core::failure", "{self}");
        }
        self
    }

    /// The work was told to end rather than going wrong.
    pub fn ended(&self) -> bool {
        matches!(self.code, C::Cancelled | C::Stopped | C::ResetStopped)
    }
}

impl std::fmt::Display for CoreFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code.name(), self.detail)
    }
}

impl std::error::Error for CoreFailure {}

impl Coded for CoreFailure {
    fn code(&self) -> ErrorCode {
        self.code
    }

    fn params(&self) -> HashMap<String, String> {
        self.params.clone()
    }
}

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
    schedule::{NotificationSinkError, ReminderError, ScheduleError},
    scheduler::SchedulerError,
    school_auth::{OtpImportError, SchoolAuthError},
    school_browser::{BrowserError, SchoolBrowserError, SubmissionError},
    storage::StorageError,
    study_profile::StudyProfileError,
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

coded!(crate::identity::IdentityError, |e| {
    use crate::identity::IdentityError as E;
    match e {
        E::Unavailable | E::Response => C::Unavailable,
        E::Network => C::Network,
        E::Timeout => C::Timeout,
        E::Storage => C::Storage,
        E::Cancelled => C::Cancelled,
        E::SignIn => C::IdentitySignIn,
        E::NotSchool => C::IdentityNotSchool,
        E::Enrolled => C::IdentityEnrolled,
        E::ReplacedRecently => C::IdentityReplacedRecently,
        E::NotEnrolled | E::NotRegistered => C::IdentityNotEnrolled,
        E::Phrase => C::IdentityPhrase,
        E::Certificate => C::IdentityCertificate,
        E::Clock => C::IdentityClock,
        E::Present => C::IdentityPresent,
    }
});

impl Coded for crate::course_reviews::ReviewError {
    fn code(&self) -> ErrorCode {
        use crate::course_reviews::ReviewError as E;
        match self {
            E::Identity(error) => error.code(),
            E::InvalidInput => C::InvalidInput,
            E::NotFound => C::Unavailable,
            E::UnknownSubject => C::ReviewsUnknownSubject,
            E::Storage => C::Storage,
            E::Suspended { .. } => C::ReviewsSuspended,
            E::Quota => C::ReviewsQuota,
            E::DailyLimit => C::ReviewsDailyLimit,
            E::ReadingStopped => C::ReviewsReadingStopped,
            E::Terms => C::ReviewsTerms,
            E::OwnerCheck(error) => error.code(),
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::Suspended { until } => named([("until", until.clone())]),
            _ => HashMap::new(),
        }
    }
}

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
coded!(ScheduleError, |e| match e {
    ScheduleError::ExamUnavailable => C::ExamUnavailable,
    ScheduleError::InvalidInput(_) => C::InvalidInput,
    ScheduleError::Compatibility(_) => C::Compatibility,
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
    SubscriptionError::Validation(_) => C::SubscriptionInvalid,
    SubscriptionError::Network(_) => C::Network,
    SubscriptionError::Storage(_) => C::Storage,
});
coded!(ResetError, |e| match e {
    ResetError::Busy => C::ResetBusy,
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

impl Coded for StudyProfileError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidAdmissionTerm { .. } => C::StudyAdmissionTerm,
            Self::InvalidEntryGrade => C::StudyEntryGrade,
            Self::DuplicateAdmissionTerm { .. } => C::StudyDuplicateTerm,
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::InvalidAdmissionTerm { term } | Self::DuplicateAdmissionTerm { term } => {
                named([("term", term.clone())])
            }
            Self::InvalidEntryGrade => HashMap::new(),
        }
    }
}

#[cfg(test)]
#[path = "tests/error_code.rs"]
mod tests;
