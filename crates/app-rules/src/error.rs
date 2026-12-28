//! What a failure is to a shell, and what a rule refuses its input with.
//!
//! Core never hands a shell text to show: a shell looks a failure's code up
//! as `error.<code>` in the shared `resources/locales` catalogs. The error's
//! `Display` text stays for logs and bug reports. Several failures share a
//! code when a person would act on them the same way. Each error type says
//! its code where it is defined.
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ErrorCode as C;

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
    AgentClientSetup => "agent-client-setup",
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
    IdentityReplacedBefore => "identity-replaced-before",
    IdentityAccountClosed => "identity-account-closed",
    IdentityNotEnrolled => "identity-not-enrolled",
    IdentityLms => "identity-lms",
    IdentityCertificate => "identity-certificate",
    IdentityClock => "identity-clock",
    ReviewsSuspended => "reviews-suspended",
    ReviewsQuota => "reviews-quota",
    ReviewsDailyLimit => "reviews-daily-limit",
    ReviewsReportLimit => "reviews-report-limit",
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

pub fn named<const N: usize>(values: [(&str, String); N]) -> HashMap<String, String> {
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
            log::warn!(target: "app_rules::error", "{self}");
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

/// Why a rule refuses what it was given: a request, or the records it reads.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RuleError {
    #[error("Exam is no longer available.")]
    ExamUnavailable,
    #[error("{0}")]
    InvalidInput(String),
    /// What the person edited changed elsewhere since they saw it.
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Compatibility(String),
    /// The records do not have the shape Core keeps them in.
    #[error("{0}")]
    Corrupt(String),
    /// The study stages a person entered do not fit together.
    #[error(transparent)]
    StudyProfile(#[from] StudyProfileError),
}

impl RuleError {
    pub(crate) fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    pub(crate) fn compatibility(message: impl Into<String>) -> Self {
        Self::Compatibility(message.into())
    }

    pub(crate) fn corrupt(message: impl Into<String>) -> Self {
        Self::Corrupt(message.into())
    }
}

impl From<String> for RuleError {
    fn from(message: String) -> Self {
        Self::InvalidInput(message)
    }
}

impl From<&str> for RuleError {
    fn from(message: &str) -> Self {
        Self::InvalidInput(message.to_string())
    }
}

impl From<serde_json::Error> for RuleError {
    fn from(error: serde_json::Error) -> Self {
        Self::Corrupt(error.to_string())
    }
}

impl Coded for RuleError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::ExamUnavailable => C::ExamUnavailable,
            Self::InvalidInput(_) => C::InvalidInput,
            Self::Conflict(_) => C::Conflict,
            Self::Compatibility(_) => C::Compatibility,
            Self::Corrupt(_) => C::Storage,
            Self::StudyProfile(error) => error.code(),
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::StudyProfile(error) => error.params(),
            _ => HashMap::new(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum StudyProfileError {
    #[error("study-stage admission term must look like 2026-1Q, got {term}")]
    InvalidAdmissionTerm { term: String },
    #[error("study-stage entry grade must be between 1 and 9")]
    InvalidEntryGrade,
    #[error("study stages cannot share admission term {term}")]
    DuplicateAdmissionTerm { term: String },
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
#[path = "tests/error.rs"]
mod tests;
