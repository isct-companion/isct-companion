//! The upload a later run has to finish or clean up, kept on disk.
use super::*;
use serde::Serialize;
use std::path::Path;

/// The name 1.4.0 kept its upload journal under.
pub(super) const OLD_JOURNAL: &str = "upload.json";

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

#[derive(Serialize, Deserialize)]
pub(super) enum Phase {
    Transfer,
    Register,
    Cleanup,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Pending {
    pub(super) registration: Registration,
    pub(super) phase: Phase,
    pub(super) retry_after: i64,
}

/// The upload to recover, beside the account's folder. It took this name
/// when the draft changed after 1.4.0, so 1.4.0's is never read; deleting
/// the account removes it (`OLD_JOURNAL`).
pub(super) fn journal(folder: &Path, uid: &str) -> PathBuf {
    super::cache::account_folder(folder, uid).with_extension("pending-upload.json")
}

/// Whether the session's account left an upload to recover.
pub(super) fn pending_upload(folder: &Path, session: &Session) -> bool {
    session
        .saved
        .as_ref()
        .filter(|saved| saved.registered)
        .is_some_and(|saved| journal(folder, &saved.uid).is_file())
}

/// The upload to recover, if one is left.
pub(super) async fn read_pending(path: &Path) -> Result<Option<Pending>, ExamError> {
    match tokio::fs::read(path).await {
        Ok(data) => serde_json::from_slice(&data)
            .map(Some)
            .map_err(|_| ExamError::Storage),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(ExamError::Storage),
    }
}

pub(super) async fn write_pending(path: &Path, pending: &Pending) -> Result<(), ExamError> {
    let data = serde_json::to_vec(pending).map_err(|_| ExamError::Storage)?;
    super::cache::write_atomically(path, &data).await
}
