//! The person's own hand-in, on every shell: their files go into the draft
//! area of the assignment's edit page they have open, and they press Save
//! there themselves. Nothing here saves or submits.
//!
//! The token user's draft area is the web session's, so an item id the page
//! names takes the files and the page lists them on its next refresh.

use super::{
    read::read, upload::upload_file, write_attempt, LmsModule, RemoteSubmission, TransportError,
    UploadFile, WritePermit,
};
use crate::{
    moodle::MoodleClient,
    session::{auth::SchoolAuthProfile, SchoolSessions},
};
use app_rules::school::lms::id_of;
use serde_json::Value;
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
        read(&self.client, &self.sessions, &permit.0, module, false).await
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
            let record = upload_file(&self.client, &attempt, draft, file).await?;
            let text = |key: &str| record.get(key).and_then(Value::as_str);
            if let Some(kind) = text("errortype") {
                let reason = text("error").unwrap_or(kind);
                refused.push(Some(format!("{}: {reason}", file.name)));
            } else if id_of(record.get("itemid")) == Some(draft) {
                refused.push(None);
            } else {
                return Err(TransportError::Uncertain("draft area".into()));
            }
        }
        Ok(refused)
    }
}
