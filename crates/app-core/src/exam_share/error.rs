//! Why something about past exams failed.
use app_infra::oauth::OAuthError;
use app_rules::error::{Coded, ErrorCode};

#[derive(Debug, thiserror::Error)]
pub enum ExamError {
    #[error("The ScienceTokyoExam request failed at the transport layer")]
    Network,
    #[error("The ScienceTokyoExam request timed out")]
    Timeout,
    #[error("The ScienceTokyoExam service is temporarily unavailable")]
    Unavailable,
    #[error("The ScienceTokyoExam API is incompatible with this app version")]
    Unsupported,
    #[error("ScienceTokyoExam returned an invalid response")]
    Response,
    #[error("No ScienceTokyoExam account is connected")]
    SignedOut,
    #[error("The ScienceTokyoExam authorization expired")]
    Expired,
    #[error("The ScienceTokyoExam account is not allowed")]
    Denied,
    #[error("The ScienceTokyoExam account needs to accept the terms")]
    Consent,
    #[error("The ScienceTokyoExam account has administrator privileges")]
    Administrator,
    #[error("The email address belongs to another ScienceTokyoExam account")]
    EmailTaken,
    #[error("The ScienceTokyoExam item is missing")]
    NotFound,
    #[error("The ScienceTokyoExam subject is missing")]
    SubjectNotFound,
    #[error("ScienceTokyoExam rejected the action")]
    Rejected,
    #[error("The teacher asked ScienceTokyoExam not to share this course's materials")]
    SharingBlocked,
    #[error("The Google identity could not be verified")]
    Identity,
    #[error("ScienceTokyoExam local storage could not be accessed")]
    Storage,
    #[error("The ScienceTokyoExam operation was cancelled")]
    Cancelled,
    #[error("This ScienceTokyoExam document has already been reported")]
    AlreadyReported,
    #[error("The ScienceTokyoExam daily request limit was reached")]
    Quota,
    #[error("The ScienceTokyoExam input is invalid")]
    InvalidInput,
    #[error("Choose at least one file to upload")]
    UploadNoFiles,
    #[error("The upload names no subject")]
    UploadSubject,
    #[error("The upload's teachers were refused")]
    UploadTeacher,
    #[error("The upload's academic year was refused")]
    UploadYear,
    #[error("The upload's occasion was refused")]
    UploadOccasion,
    #[error("The upload's occasion number was refused")]
    UploadOccasionNumber,
    #[error("The upload's role was refused")]
    UploadRole,
    #[error("A subject or teacher of the upload no longer exists")]
    UploadNotFound,
    #[error("The upload note exceeds the length limit")]
    UploadNoteLength,
    #[error("The selected upload files could not be prepared")]
    UploadFile,
    #[error("Only images can be combined into one upload")]
    UploadMixed,
    #[error("The upload exceeds the file size limit")]
    UploadSize,
    #[error("ScienceTokyoExam already has this material")]
    UploadDuplicate,
    #[error("The ScienceTokyoExam upload limit was reached")]
    UploadQuota,
    #[error("The upload result needs to be recovered")]
    UploadPending,
    #[error("The uploaded file is still referenced")]
    UploadInUse,
    #[error("The upload is already registered")]
    UploadRegistered,
}

// A failure anyone meets the same way everywhere (offline, timed out, this
// device's storage, cancelled, a malformed request) takes the shared code;
// only a failure the person acts on differently on this service gets an
// `exam-share-` code of its own.
impl Coded for ExamError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Network => ErrorCode::Network,
            Self::Timeout => ErrorCode::Timeout,
            Self::Unavailable | Self::Response => ErrorCode::Unavailable,
            Self::Storage => ErrorCode::Storage,
            Self::Cancelled => ErrorCode::Cancelled,
            Self::InvalidInput => ErrorCode::InvalidInput,
            Self::Unsupported => ErrorCode::ExamShareUnsupported,
            Self::SignedOut => ErrorCode::ExamShareSignedOut,
            Self::Expired => ErrorCode::ExamShareExpired,
            Self::Denied => ErrorCode::ExamShareDenied,
            Self::Consent => ErrorCode::ExamShareConsent,
            Self::Administrator => ErrorCode::ExamShareAdministrator,
            Self::EmailTaken => ErrorCode::ExamShareEmailTaken,
            Self::NotFound | Self::SubjectNotFound => ErrorCode::ExamShareNotFound,
            Self::Rejected => ErrorCode::ExamShareRejected,
            Self::SharingBlocked => ErrorCode::ExamShareSharingBlocked,
            Self::Identity => ErrorCode::ExamShareIdentity,
            Self::AlreadyReported => ErrorCode::ExamShareAlreadyReported,
            Self::Quota => ErrorCode::ExamShareQuota,
            Self::UploadNoFiles => ErrorCode::ExamShareUploadNoFiles,
            Self::UploadSubject => ErrorCode::ExamShareUploadSubject,
            Self::UploadTeacher => ErrorCode::ExamShareUploadTeacher,
            Self::UploadYear => ErrorCode::ExamShareUploadYear,
            Self::UploadOccasion => ErrorCode::ExamShareUploadOccasion,
            Self::UploadOccasionNumber => ErrorCode::ExamShareUploadOccasionNumber,
            Self::UploadRole => ErrorCode::ExamShareUploadRole,
            Self::UploadNotFound => ErrorCode::ExamShareUploadNotFound,
            Self::UploadNoteLength => ErrorCode::ExamShareUploadNoteLength,
            Self::UploadFile => ErrorCode::ExamShareUploadFile,
            Self::UploadMixed => ErrorCode::ExamShareUploadMixed,
            Self::UploadSize => ErrorCode::ExamShareUploadSize,
            Self::UploadDuplicate => ErrorCode::ExamShareUploadDuplicate,
            Self::UploadQuota => ErrorCode::ExamShareUploadQuota,
            Self::UploadPending | Self::UploadInUse | Self::UploadRegistered => {
                ErrorCode::ExamShareUploadPending
            }
        }
    }
}

impl ExamError {
    pub(super) fn temporarily_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable | Self::Network | Self::Timeout)
    }

    /// The failure of an endpoint that names no item. It is always there while
    /// the service works, so a 404 of it is the service failing and never the
    /// missing item whose kept copy `Turn::open` erases.
    pub(super) fn of_endpoint_without_item(self) -> Self {
        match self {
            Self::NotFound => Self::Unavailable,
            error => error,
        }
    }

    /// The service refused what was sent, so sending it again is refused
    /// too: an upload it refused leaves an orphaned file to roll back. Every
    /// other failure either may have reached the service unseen, ended the
    /// session or stopped here. No wildcard, so each new variant is placed.
    pub(super) fn refused_by_service(&self) -> bool {
        match self {
            Self::Network
            | Self::Timeout
            | Self::Unavailable
            | Self::Response
            | Self::Unsupported
            | Self::SignedOut
            | Self::Expired
            | Self::Denied
            | Self::Consent
            | Self::Administrator
            | Self::EmailTaken
            | Self::Identity
            | Self::Storage
            | Self::Cancelled
            | Self::UploadPending
            | Self::UploadInUse
            | Self::UploadRegistered => false,
            Self::NotFound
            | Self::SubjectNotFound
            | Self::Rejected
            | Self::SharingBlocked
            | Self::AlreadyReported
            | Self::Quota
            | Self::InvalidInput
            | Self::UploadNoFiles
            | Self::UploadSubject
            | Self::UploadTeacher
            | Self::UploadYear
            | Self::UploadOccasion
            | Self::UploadOccasionNumber
            | Self::UploadRole
            | Self::UploadNotFound
            | Self::UploadNoteLength
            | Self::UploadFile
            | Self::UploadMixed
            | Self::UploadSize
            | Self::UploadDuplicate
            | Self::UploadQuota => true,
        }
    }
}

impl From<OAuthError> for ExamError {
    fn from(error: OAuthError) -> Self {
        match error {
            OAuthError::Cancelled => Self::Cancelled,
            OAuthError::Timeout => Self::Timeout,
            OAuthError::Configuration => Self::Unavailable,
            _ => Self::Identity,
        }
    }
}
