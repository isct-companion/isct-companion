//! The upload a later run has to finish or clean up, kept on disk.
use super::*;
use app_infra::clock;
use serde::Serialize;
use std::{io, path::Path};

const RECOVERY_DELAY: i64 = 60;

/// What registers a file at the service once it is at the storage.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Registration {
    #[serde(flatten)]
    pub(super) fields: ExamUploadDraft,
    pub(super) storage_path: String,
    pub(super) file_name: String,
    pub(super) file_size: u32,
    pub(super) file_type: String,
    pub(super) file_hash: String,
}

/// The step an upload was at when its run ended.
#[derive(Serialize, Deserialize)]
pub(super) enum Phase {
    /// The file may be at the storage, and nothing refers to it.
    Transfer,
    /// The service may have registered it.
    Register,
    /// The service refused it, and its file is still to be removed.
    Cleanup,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Pending {
    pub(super) registration: Registration,
    pub(super) phase: Phase,
    /// No recovery starts before this, in Unix seconds.
    pub(super) retry_after: i64,
}

impl Pending {
    /// A file about to be sent.
    pub(super) fn transfer(registration: Registration) -> Self {
        Self {
            registration,
            phase: Phase::Transfer,
            retry_after: recovery_time(),
        }
    }

    pub(super) fn hold_back(&mut self) {
        self.retry_after = recovery_time();
    }

    pub(super) fn is_held_back(&self) -> bool {
        clock::now().timestamp() < self.retry_after
    }
}

fn recovery_time() -> i64 {
    clock::now().timestamp() + RECOVERY_DELAY
}

/// Where an account's upload to recover is kept, beside its folder.
pub(super) struct Journal(pub(super) PathBuf);

impl Journal {
    /// It took this name when the draft changed after 1.4.0, so 1.4.0's is
    /// never read; deleting the account removes that one too.
    pub(super) fn of(folder: &Path, uid: &str) -> Self {
        Self(cache::account_folder(folder, uid).with_extension("pending-upload.json"))
    }

    pub(super) fn is_kept(&self) -> bool {
        self.0.is_file()
    }

    /// The upload to recover, if one is left.
    pub(super) async fn read(&self) -> Result<Option<Pending>, ExamError> {
        match tokio::fs::read(&self.0).await {
            Ok(data) => serde_json::from_slice(&data)
                .map(Some)
                .map_err(|_| ExamError::Storage),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(ExamError::Storage),
        }
    }

    pub(super) async fn write(&self, pending: &Pending) -> Result<(), ExamError> {
        let data = serde_json::to_vec(pending).map_err(|_| ExamError::Storage)?;
        cache::write_atomically(&self.0, &data).await
    }

    pub(super) async fn remove(&self) -> Result<(), ExamError> {
        let removed = tokio::fs::remove_file(&self.0).await;
        removed.map_err(|_| ExamError::Storage)
    }

    pub(super) async fn remove_if_kept(&self) -> Result<(), ExamError> {
        match tokio::fs::remove_file(&self.0).await {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(ExamError::Storage),
            _ => Ok(()),
        }
    }
}

/// Whether the session's account left an upload to recover.
pub(super) fn pending_upload(folder: &Path, session: &Session) -> bool {
    let registered = session.saved.as_ref().filter(|saved| saved.registered);
    registered.is_some_and(|saved| Journal::of(folder, &saved.uid).is_kept())
}

impl ExamShare {
    pub(super) fn upload_journal(&self, uid: &str) -> Journal {
        Journal::of(&self.folder, uid)
    }

    /// The account's journal, and the one 1.4.0 kept under its old name.
    pub(super) fn upload_journals(&self, uid: &str) -> [Journal; 2] {
        let old = self.account_folder(uid).with_extension("upload.json");
        [self.upload_journal(uid), Journal(old)]
    }
}
