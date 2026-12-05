use serde::{Deserialize, Serialize};

/// A newer release for this device and where it comes from: its release page
/// on the desktop (whose native updater fetches the signed bundle), the APK
/// on Android, the App Store page on iOS and iPadOS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRelease {
    pub version: String,
    pub url: String,
}

/// What the update checks know. Shells read `Core::app_update` on start and
/// follow `app-update` events; they show the prompt and install, nothing more.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdate {
    /// A manual check found the running version current.
    pub up_to_date: bool,
    /// A release newer than the running version, as that check found it.
    pub release: Option<AppRelease>,
    /// Whether the update prompt offers `release` (`prompts`). A check the
    /// person started shows its release where they started it instead.
    pub prompt: bool,
}
