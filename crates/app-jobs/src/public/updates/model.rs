//! An update as the shells show it.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRelease {
    pub version: String,
    pub url: String,
    /// The changes the release notes list (`release_notes`), which the
    /// update prompt shows; empty when they could not be read.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdate {
    /// A manual check found the running version current.
    pub up_to_date: bool,
    /// A manual check could not read the listing; whatever an earlier check
    /// found still stands.
    pub check_failed: bool,
    pub release: Option<AppRelease>,
    pub prompt: bool,
}
