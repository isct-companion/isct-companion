//! The person's own hand-in, on every shell: their files go into the draft
//! area of the assignment's edit page they have open, and they press Save
//! there themselves. Nothing here saves or submits.
//!
//! The token user's draft area is the web session's, so an item id the page
//! names takes the files and the page lists them on its next refresh.

use super::{
    read, upload_files, LmsModule, RemoteSubmission, TransportError, UploadFile, WritePermit,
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

    /// The assignment's settings and its submitted files, which the files
    /// are checked against.
    pub async fn submission(
        &self,
        permit: &WritePermit,
        module: LmsModule,
    ) -> Result<RemoteSubmission, TransportError> {
        read(&self.client, &self.sessions, &permit.0, module, false).await
    }

    /// Uploads `files` into the page's draft area `draft`, one after another.
    pub async fn upload(
        &self,
        permit: &WritePermit,
        draft: u64,
        files: &[UploadFile],
    ) -> Result<(), TransportError> {
        if draft == 0 {
            return Err(TransportError::NotSent("no draft area".into()));
        }
        upload_files(&self.client, &self.sessions, permit, draft, files)
            .await
            .map(|_| ())
    }
}
