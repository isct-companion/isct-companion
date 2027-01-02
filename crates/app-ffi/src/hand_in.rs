//! A phone supplies only its current selection; Core owns the draft request.
use crate::{SdkError, Session};
use std::sync::Arc;

#[derive(uniffi::Object)]
pub struct UploadReceipt(app_core::hand_in::DraftUpload);

impl std::fmt::Debug for UploadReceipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadReceipt")
            .field("id", &self.0.id)
            .finish()
    }
}

#[uniffi::export]
impl UploadReceipt {
    /// Once the LMS answered for every file: whether it took them all with
    /// nothing to warn of. An error says why it did not answer.
    pub async fn uploaded(&self) -> Result<bool, SdkError> {
        Ok(self.0.uploaded().await?)
    }
}

/// A file the shell received (shared into the app, dropped on an assignment),
/// by its path and the name it is handed in under.
#[derive(Clone, Debug, uniffi::Record)]
pub struct SharedFile {
    pub path: String,
    pub name: String,
}

/// What the LMS page says while Core fills its draft area, in the app's language.
#[derive(Clone, Debug, uniffi::Record)]
pub struct UploadMessages {
    pub waiting: String,
    pub queued: String,
    pub failed: String,
    /// `{reason}` is the LMS's own words.
    pub refused: String,
    /// Warnings for files over a limit of the assignment; `{file}` names the
    /// file and `{max}` the limit.
    pub too_many_files: String,
    pub file_too_large: String,
}

/// The draft page to show, and word of how the LMS takes the files there.
#[derive(Clone, Debug, uniffi::Record)]
pub struct PreparedHandIn {
    /// Names it to `cancel_hand_in`.
    pub id: String,
    pub url: String,
    pub receipt: Arc<UploadReceipt>,
}

#[uniffi::export]
impl Session {
    /// Queues the selected files for the current assignment's LMS draft page.
    pub async fn prepare_hand_in(
        &self,
        assignment_id: String,
        files: Vec<SharedFile>,
        messages: UploadMessages,
    ) -> Result<PreparedHandIn, SdkError> {
        self.run_blocking(move |inner| {
            let paths = files
                .into_iter()
                .map(|file| (std::path::PathBuf::from(file.path), file.name))
                .collect();
            let browser = inner.core.school_browser()?;
            let upload = app_core::hand_in::prepare_assignment_submission(
                &browser,
                &inner.core.store,
                &assignment_id,
                paths,
                app_core::hand_in::SubmissionMessages {
                    waiting: messages.waiting,
                    queued: messages.queued,
                    failed: messages.failed,
                    refused: messages.refused,
                    too_many_files: messages.too_many_files,
                    file_too_large: messages.file_too_large,
                },
            )?;
            Ok(PreparedHandIn {
                id: upload.id.clone(),
                url: upload.url.clone(),
                receipt: Arc::new(UploadReceipt(upload)),
            })
        })
        .await
    }

    pub fn cancel_hand_in(&self, id: String) -> Result<(), SdkError> {
        self.inner.check_open()?;
        self.inner.core.school_browser()?.cancel_submission(&id);
        Ok(())
    }
}
