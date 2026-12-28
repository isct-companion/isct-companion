//! What reviews keep on this device beside the day's file.
use super::ReviewError;
use app_infra::files::durable_replace;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "kept.json";

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Kept {
    pub(super) terms_accepted: bool,
    /// Texts of others the person does not want to see.
    pub(super) hidden: Vec<String>,
}

impl Kept {
    pub(super) fn load(folder: &Path) -> Result<Self, ReviewError> {
        match std::fs::read(folder.join(FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| ReviewError::Storage),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err(ReviewError::Storage),
        }
    }

    pub(super) fn save(&self, folder: &Path) -> Result<(), ReviewError> {
        let bytes = serde_json::to_vec(self).map_err(|_| ReviewError::Storage)?;
        std::fs::create_dir_all(folder)
            .and_then(|()| durable_replace(&folder.join(FILE), &bytes))
            .map_err(|_| ReviewError::Storage)
    }
}
