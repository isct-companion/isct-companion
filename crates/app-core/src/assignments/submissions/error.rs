//! Why an LMS write is refused or failed.
use app_local::{
    files::workspaces::{HandInError, WorkspaceError},
    store,
};
use app_rules::error::{Coded, ErrorCode};
use app_school::moodle::submission::{Limit, TransportError};
use serde::Serialize;

/// An assignment kind or state this version does not write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Unsupported {
    /// The assignment takes no files.
    NoFiles,
    /// Online text would have to be sent back with every save.
    OnlineText,
    /// A save would stay a draft until submitted for grading.
    Drafts,
    Statement,
    Team,
    TimeLimit,
    /// The LMS takes no save or removal now: closed, locked or past the
    /// cut-off.
    Closed,
    /// The workspace hands in a ZIP, whose bytes are not the same each time
    /// it is packed.
    Zip,
    /// Accepted types are named by group, which Core cannot check yet.
    FileTypeGroups,
}

impl Unsupported {
    pub fn name(self) -> &'static str {
        match self {
            Self::NoFiles => "no-files",
            Self::OnlineText => "online-text",
            Self::Drafts => "drafts",
            Self::Statement => "statement",
            Self::Team => "team",
            Self::TimeLimit => "time-limit",
            Self::Closed => "closed",
            Self::Zip => "zip",
            Self::FileTypeGroups => "file-type-groups",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SubmissionError {
    #[error(transparent)]
    Workspace(#[from] WorkspaceError),
    #[error(transparent)]
    HandIn(#[from] HandInError),
    #[error("{0}")]
    Storage(String),
    #[error("{0}")]
    Input(String),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("This assignment cannot be written from here ({})", .0.name())]
    Unsupported(Unsupported),
    #[error("The files exceed the assignment's limit ({})", .0.name())]
    Limit(Limit),
    #[error("The LMS already holds a submission: {replaced:?} would be replaced, {removed:?} removed, {added:?} added")]
    RemoteNotEmpty {
        added: Vec<String>,
        replaced: Vec<String>,
        removed: Vec<String>,
    },
    #[error("The LMS holds no submission to remove")]
    NothingToRemove,
    #[error("The LMS submission changed after it was prepared")]
    RemoteConflict,
    #[error("The files to hand in changed after they were prepared")]
    FilesChanged,
    #[error("The confirmation does not match the prepared submission ({0})")]
    ConfirmationMismatch(&'static str),
    #[error("The preparation expired or is unknown")]
    Expired,
    #[error("Another write to this assignment is in progress")]
    InProgress,
    #[error("Whether an earlier write reached the LMS is not known yet")]
    OutcomeUnknown,
    /// The person's switch, "Allow AI agents to write to LMS", is off.
    #[error("Writing to the LMS is turned off in Settings")]
    WritesDisabled,
    /// The LMS account or its generation changed since the preparation.
    #[error("The school account changed after the submission was prepared")]
    IdentityChanged,
    /// A ledger this version does not read; it is kept as it is and LMS
    /// writes stay off.
    #[error("The submission ledger has format {found}, which this version cannot read (it reads {expected}); LMS writes are off")]
    UnsupportedLedger { found: i64, expected: i64 },
}

impl Coded for SubmissionError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Workspace(e) => e.code(),
            Self::HandIn(e) => e.code(),
            Self::Storage(_) => ErrorCode::Storage,
            Self::Input(_) => ErrorCode::InvalidInput,
            Self::Transport(e) => e.code(),
            Self::Unsupported(_) => ErrorCode::SubmissionUnsupported,
            Self::Limit(_) => ErrorCode::SubmissionLimit,
            Self::RemoteNotEmpty { .. } => ErrorCode::SubmissionRemoteNotEmpty,
            Self::NothingToRemove => ErrorCode::SubmissionNothingToRemove,
            Self::RemoteConflict => ErrorCode::SubmissionRemoteConflict,
            Self::FilesChanged => ErrorCode::SubmissionFilesChanged,
            Self::ConfirmationMismatch(_) => ErrorCode::SubmissionConfirmationMismatch,
            Self::Expired => ErrorCode::SubmissionExpired,
            Self::InProgress => ErrorCode::SubmissionInProgress,
            Self::OutcomeUnknown => ErrorCode::SubmissionOutcomeUnknown,
            Self::WritesDisabled => ErrorCode::LmsWritesDisabled,
            Self::IdentityChanged => ErrorCode::SubmissionIdentityChanged,
            Self::UnsupportedLedger { .. } => ErrorCode::Compatibility,
        }
    }
}

impl From<std::io::Error> for SubmissionError {
    fn from(error: std::io::Error) -> Self {
        Self::Storage(app_infra::files::failure_text(&error))
    }
}

impl From<serde_json::Error> for SubmissionError {
    fn from(error: serde_json::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<store::DataError> for SubmissionError {
    fn from(error: store::DataError) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<Unsupported> for SubmissionError {
    fn from(reason: Unsupported) -> Self {
        Self::Unsupported(reason)
    }
}
