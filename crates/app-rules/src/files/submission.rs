//! Files and size limits shared by workspace packing and the draft uploader.
use base64::Engine;
use serde::Serialize;
pub const MAX_SUBMISSION_FILES: usize = 32;
pub const MAX_SUBMISSION_BYTES: usize = 20 * 1024 * 1024;
/// One file for the draft area, base64 as the page's uploader takes it.
#[derive(Clone, Debug, Serialize)]
pub struct SubmissionFile {
    pub name: String,
    pub data: String,
}

impl SubmissionFile {
    /// A file a shell read, under the name the draft area shows.
    pub fn from_bytes(name: String, bytes: &[u8]) -> Self {
        Self {
            name,
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        }
    }
}
