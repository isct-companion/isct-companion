//! What the submission service and the person's hand-in ask of the LMS: the
//! transport's interface and the values that cross it. Whether a write may go
//! out, that it goes out once and what became of it are the service's, never
//! the transport's.

use crate::session::Permit;
#[cfg(feature = "agent")]
use app_infra::http::BoxFuture;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
#[cfg(feature = "agent")]
use std::sync::Arc;

/// The site and user the transport reads and writes as.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LmsIdentity {
    pub site: String,
    /// The Moodle user id the site reports.
    pub user_id: u64,
}

/// An assignment's LMS module as its stored row names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LmsModule {
    pub cmid: u64,
    /// The LMS course id, when the row carries it.
    pub course: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteStatus {
    New,
    Draft,
    Submitted,
    Reopened,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFile {
    pub name: String,
    pub bytes: u64,
}

/// A file of the submission as the LMS served it, by its content.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteContent {
    pub name: String,
    pub sha256: String,
}

/// The student's submission of the current attempt, as the LMS reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteState {
    pub attempt: u32,
    pub status: RemoteStatus,
    /// The file area; Core keeps it by name.
    pub files: Vec<RemoteFile>,
    /// Unix seconds. A save moves it; a removal does not.
    pub time_modified: i64,
}

impl RemoteState {
    /// Whether this attempt holds a submission a save would replace.
    pub fn holds_content(&self) -> bool {
        !self.files.is_empty()
            || matches!(self.status, RemoteStatus::Draft | RemoteStatus::Submitted)
    }
}

/// The assignment settings a write depends on, read with the state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmissionRules {
    /// `lastattempt.canedit`: the LMS takes a save or removal now.
    pub can_edit: bool,
    pub locked: bool,
    /// `submissiondrafts`: a save stays a draft until submitted for grading.
    pub drafts: bool,
    pub statement: bool,
    pub team: bool,
    pub time_limit: bool,
    pub files_enabled: bool,
    pub online_text: bool,
    /// 0 when the assignment sets none.
    pub max_files: u32,
    /// Per file; 0 when the assignment sets none.
    pub max_file_bytes: u64,
    /// `filetypeslist` entries; empty accepts any.
    pub file_types: Vec<String>,
    /// Unix seconds. After it the submission is final.
    pub cutoff: Option<i64>,
}

/// One assignment as the transport reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSubmission {
    pub identity: LmsIdentity,
    pub assign_id: u64,
    pub cmid: u64,
    pub state: RemoteState,
    pub rules: SubmissionRules,
    /// The files' content, when the read was asked for it and could get
    /// every file; sorted by name.
    pub content: Option<Vec<RemoteContent>>,
}

/// The right to act on the LMS account for one account generation. A write
/// holds one from its preflight read through its upload and save, so the
/// account cannot change between them unnoticed.
pub struct WritePermit(pub(super) Permit);

impl WritePermit {
    pub fn generation(&self) -> u64 {
        self.0.generation()
    }

    #[cfg(all(feature = "agent", feature = "test-support"))]
    pub fn for_test(generation: u64) -> Self {
        Self(Permit::for_test(generation))
    }
}

/// A file the transport uploads: a snapshot in the app data directory, or a
/// file the person chose. Read whole when it goes up, and only if it still
/// has this size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadFile {
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
}

/// Why one transport call did not complete.
#[derive(Clone, Debug, thiserror::Error, Serialize)]
#[serde(tag = "kind", content = "message", rename_all = "camelCase")]
pub enum TransportError {
    /// The request never reached the LMS: offline, a refused connection.
    #[error("The LMS was not reached: {0}")]
    NotSent(String),
    /// The LMS answered that it did not do it, with its codes or its reason.
    #[error("The LMS refused: {0}")]
    Rejected(String),
    /// The LMS refused this file in its own words, which name the person's
    /// file: they are for the page, never the log.
    #[error("The LMS refused a file")]
    FileRefused(String),
    /// The request may have reached the LMS and no answer says what it did:
    /// a timeout, a dropped connection, an unreadable reply.
    #[error("The LMS did not answer: {0}")]
    Uncertain(String),
    /// The token was refused before anything was done.
    #[error("Signing in to the LMS again is needed")]
    SignInRequired,
}

impl app_rules::error::Coded for TransportError {
    fn code(&self) -> app_rules::error::ErrorCode {
        use app_rules::error::ErrorCode as C;
        match self {
            Self::NotSent(_) | Self::Uncertain(_) => C::Network,
            Self::Rejected(_) | Self::FileRefused(_) => C::SubmissionRejected,
            Self::SignInRequired => C::SignInRequired,
        }
    }
}

/// The right to write, which every write of a transport takes: code that can
/// reach a transport still cannot drive its writes. Nothing copies one. The
/// one way to it is `LmsSubmissions::new`, whose caller hands it to the
/// submission service and to nobody else.
#[cfg(feature = "agent")]
pub struct WriteGrant {
    pub(super) _sealed: (),
}

/// What the submission service needs from the LMS and nothing more. It is
/// apart from `MoodleFunction`, whose closed list stays read-only, and each
/// write takes a [`WriteGrant`].
#[cfg(feature = "agent")]
pub trait SubmissionTransport: Send + Sync {
    /// A permit for the LMS account now.
    fn permit(&self) -> Result<WritePermit, TransportError>;
    /// One assignment's submission, as the LMS holds it now, with the
    /// content of its files when `content` asks for it.
    fn read(
        self: Arc<Self>,
        permit: Arc<WritePermit>,
        module: LmsModule,
        content: bool,
    ) -> BoxFuture<'static, Result<RemoteSubmission, TransportError>>;
    /// Uploads `files` into one new draft area and returns its item id.
    fn upload<'a>(
        &'a self,
        grant: &'a WriteGrant,
        permit: &'a WritePermit,
        files: &'a [UploadFile],
    ) -> BoxFuture<'a, Result<u64, TransportError>>;
    /// Saves the submission from draft area `draft`, which replaces the
    /// whole file area. With drafts off, this is the submission.
    fn save<'a>(
        &'a self,
        grant: &'a WriteGrant,
        permit: &'a WritePermit,
        assign_id: u64,
        draft: u64,
    ) -> BoxFuture<'a, Result<(), TransportError>>;
    /// Removes the submission's content.
    fn remove<'a>(
        &'a self,
        grant: &'a WriteGrant,
        permit: &'a WritePermit,
        assign_id: u64,
    ) -> BoxFuture<'a, Result<(), TransportError>>;
}
