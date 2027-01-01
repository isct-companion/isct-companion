//! The LMS writes over the token REST service: the closed list of writes,
//! the draft upload, and the reads every write is checked against and
//! settled by (`approach/lms-token-rest-transport`). The submission service
//! (desktop, `agent`) uploads, saves and removes; the person's own hand-in
//! ([`HandInUploads`], every shell) only uploads into the draft area of the
//! edit page they have open, and they save it there.
//!
//! No read path reaches a write. [`MoodleWrite`] never leaves this module.
//! Every save or removal takes the submission service's `WriteGrant`, which
//! only who makes the transport gets; an upload goes only into a draft area,
//! which changes no submission until it is saved. Writes follow the read rules:
//! a POST form with the token in the body, redirects off, TLS verified, the
//! app User-Agent (all from `hosts::Http`), the error envelope and any warning
//! taken as failure, and no token in a URL or a log line. Reads run as
//! operations of the LMS site session under the write's account permit
//! (`WritePermit`), which the service holds from its preflight read through
//! the upload and the save; a write goes out on one attempt and never runs
//! again. A verification also downloads the submitted files over the token
//! (a POST to `webservice/pluginfile.php`, a read) so the service can
//! compare their content with the snapshot.
mod contract;
mod errors;
mod hand_in;
mod limits;
mod read;
mod remote;
#[cfg(feature = "agent")]
mod service;
mod upload;

pub use contract::{
    LmsIdentity, LmsModule, RemoteContent, RemoteFile, RemoteState, RemoteStatus, RemoteSubmission,
    SubmissionRules, TransportError, UploadFile, WritePermit,
};
#[cfg(feature = "agent")]
pub use contract::{SubmissionTransport, WriteGrant};
pub use hand_in::HandInUploads;
pub use limits::{excess, Excess, HandInIssues, HandInLimits};
#[cfg(feature = "agent")]
pub use limits::{within_limits, Breach, Limit};
#[cfg(feature = "agent")]
pub use service::LmsSubmissions;

use crate::session::{Attempt, Permit, SchoolSessions, Site};
use std::time::Duration;

/// The closed list of LMS writes, from the write survey (`docs/lms-api`).
#[derive(Clone, Copy)]
enum MoodleWrite {
    /// `webservice/upload.php`: one file into the person's draft area.
    UploadDraftFile,
    /// `mod_assign_save_submission`: the draft area replaces the file area;
    /// with drafts off, this is the submission.
    #[cfg(feature = "agent")]
    SaveSubmission,
    /// `mod_assign_remove_submission`: deletes the submission's content.
    #[cfg(feature = "agent")]
    RemoveSubmission,
}

impl MoodleWrite {
    const fn name(self) -> &'static str {
        match self {
            Self::UploadDraftFile => "webservice/upload.php",
            #[cfg(feature = "agent")]
            Self::SaveSubmission => "mod_assign_save_submission",
            #[cfg(feature = "agent")]
            Self::RemoveSubmission => "mod_assign_remove_submission",
        }
    }
}

/// A read's deadline, from its start: a sign-in, a few calls and the
/// submitted files.
const READ_DEADLINE: Duration = Duration::from_secs(5 * 60);
/// A write's attempt outlives its requests, which carry their own limits.
const WRITE_DEADLINE: Duration = Duration::from_secs(60 * 60);

/// A write's attempt: nothing sent yet. Its token writes need no site
/// session; only a token launch gets one.
async fn write_attempt(sessions: &SchoolSessions, permit: &Permit) -> Attempt {
    sessions
        .write_attempt(Site::Lms, permit, tokio::time::Instant::now() + WRITE_DEADLINE)
        .await
}
