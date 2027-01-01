//! The person's own hand-in, on every shell: their files go into the draft
//! area of the assignment's edit page they have open, and they press Save
//! there themselves. Nothing here saves or submits.
//!
//! The token user's draft area is the web session's, so an item id the page
//! names takes the files and the page lists them on its next refresh.

use super::{
    read::read_submission,
    upload::{upload_file, Uploaded},
    write_attempt, LmsModule, RemoteSubmission, TransportError, UploadFile, WritePermit,
};
use crate::{
    moodle::MoodleClient,
    session::{auth::SchoolAuthProfile, SchoolSessions},
};
use std::sync::Arc;

pub struct HandInUploads {
    client: Arc<MoodleClient>,
    sessions: SchoolSessions,
}

impl HandInUploads {
    pub fn new(client: Arc<MoodleClient>, sessions: SchoolSessions) -> Self {
        Self { client, sessions }
    }

    /// A permit for the LMS account now, held from the limits read through
    /// the last file.
    pub fn permit(&self) -> Result<WritePermit, TransportError> {
        self.sessions
            .permit(SchoolAuthProfile::Science)
            .map(WritePermit)
            .ok_or_else(|| TransportError::NotSent("signing out or resetting".into()))
    }

    /// The assignment's limits and its submitted files.
    pub async fn submission(
        &self,
        permit: &WritePermit,
        module: LmsModule,
    ) -> Result<RemoteSubmission, TransportError> {
        read_submission(&self.client, &self.sessions, &permit.0, module, false).await
    }

    /// Uploads `files` into the page's draft area `draft`, one after another.
    /// The LMS alone judges them. As in its own file area, one it refuses
    /// does not stop the others; answers each file's refusal, if any, in the
    /// LMS's words.
    pub async fn upload(
        &self,
        permit: &WritePermit,
        draft: u64,
        files: &[UploadFile],
    ) -> Result<Vec<Option<String>>, TransportError> {
        let attempt = write_attempt(&self.sessions, &permit.0).await;
        let mut refused = Vec::new();
        for file in files {
            match upload_file(&self.client, &attempt, draft, file).await? {
                Uploaded::Refused { code, reason } => {
                    let reason = reason.unwrap_or(code);
                    refused.push(Some(format!("{}: {reason}", file.name)));
                }
                Uploaded::Stored { draft: into, .. } if into == Some(draft) => refused.push(None),
                Uploaded::Stored { .. } => {
                    return Err(TransportError::Uncertain("draft area".into()));
                }
            }
        }
        Ok(refused)
    }
}
