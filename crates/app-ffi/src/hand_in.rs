//! A phone supplies only its current selection; Core owns the draft request.
use crate::{Operation, OperationResult, SdkError, Session};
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
    /// Whether the files reached the page's draft area, or why not.
    pub async fn uploaded(&self) -> Result<(), SdkError> {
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
    /// Lines for files over a limit of the assignment; `{file}` names the
    /// file and `{max}` the limit.
    pub too_many_files: String,
    pub file_too_large: String,
    pub file_type: String,
    pub file_name: String,
    pub file_name_taken: String,
}

#[uniffi::export]
impl Session {
    /// Queues the selected files for the current assignment's LMS draft page.
    pub fn prepare_hand_in(
        &self,
        assignment_id: String,
        files: Vec<SharedFile>,
        messages: UploadMessages,
    ) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            let paths = files
                .into_iter()
                .map(|file| (std::path::PathBuf::from(file.path), file.name))
                .collect();
            let browser = i.core.school_browser()?;
            let upload = app_core::hand_in::prepare_assignment_submission(
                &browser,
                &i.core.store,
                &assignment_id,
                paths,
                app_core::hand_in::SubmissionMessages {
                    waiting: messages.waiting,
                    queued: messages.queued,
                    failed: messages.failed,
                    too_many_files: messages.too_many_files,
                    file_too_large: messages.file_too_large,
                    file_type: messages.file_type,
                    file_name: messages.file_name,
                    file_name_taken: messages.file_name_taken,
                },
            )?;
            Ok(OperationResult::DraftUpload {
                id: upload.id.clone(),
                url: upload.url.clone(),
                receipt: Arc::new(UploadReceipt(upload)),
            })
        })
    }

    pub fn cancel_hand_in(&self, id: String) -> Result<(), SdkError> {
        self.inner.core.school_browser()?.cancel_submission(&id);
        Ok(())
    }
}
