//! What the rest of the app sees of cloud sync: the providers and their
//! state, the tasks, the versions kept, and what a restore would do.
use super::CloudSyncError;
use app_local::store::RestoreChanges;
use app_rules::{error::CoreFailure, freshness::backoff};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CloudSyncState"))]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    pub syncing: bool,
    #[serde(default)]
    pub automatic: bool,
    #[serde(default)]
    pub local_version: String,
    pub providers: Vec<ProviderState>,
    pub versions: Vec<CloudVersion>,
    /// The restore list, newest first, deduplicated across clouds.
    #[serde(default)]
    pub history: Vec<CloudHistoryEntry>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    /// A cloud is on, every one that is holds this device's content and no
    /// transfer is unfinished: nothing here is missing from the restore list.
    /// Derived for readers only.
    #[serde(default)]
    pub uploaded: bool,
    #[serde(default)]
    pub clock_skew: bool,
}

impl SyncState {
    pub(super) fn is_enabled(&self, provider: CloudProvider) -> bool {
        self.providers
            .iter()
            .any(|row| row.provider == provider && row.enabled)
    }

    pub(super) fn provider_mut(
        &mut self,
        provider: CloudProvider,
    ) -> Result<&mut ProviderState, CloudSyncError> {
        self.providers
            .iter_mut()
            .find(|row| row.provider == provider)
            .ok_or(CloudSyncError::UnsupportedProvider)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum CloudProvider {
    GoogleDrive,
    Icloud,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CloudProviderState"))]
#[serde(rename_all = "camelCase")]
pub struct ProviderState {
    pub provider: CloudProvider,
    pub enabled: bool,
    pub last_synced_at: Option<String>,
    #[serde(default)]
    pub failure: Option<CoreFailure>,
    #[serde(default)]
    pub synced_version: Option<String>,
    /// Set while the provider's copy is in a newer build's backup format: it
    /// neither reads nor uploads until this app is updated, and its next
    /// successful sync clears it.
    #[serde(default)]
    pub blocked: Option<FormatMismatch>,
}

impl ProviderState {
    /// A provider nothing was exchanged with yet.
    pub(super) fn new(provider: CloudProvider, enabled: bool) -> Self {
        Self {
            provider,
            enabled,
            last_synced_at: None,
            failure: None,
            synced_version: None,
            blocked: None,
        }
    }
}

/// A cloud copy's backup format and the one this build reads and writes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FormatMismatch {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub found: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub supported: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CloudTask"))]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub direction: Direction,
    pub version: String,
    pub created_at: String,
    pub deliveries: Vec<Delivery>,
}

impl Task {
    pub(super) fn has(&self, status: DeliveryStatus) -> bool {
        self.deliveries
            .iter()
            .any(|delivery| delivery.status == status)
    }

    pub(super) fn is_unfinished(&self) -> bool {
        self.deliveries
            .iter()
            .any(|delivery| delivery.status != DeliveryStatus::Completed)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CloudDirection"))]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Upload,
    Pull,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CloudDelivery"))]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub provider: CloudProvider,
    pub status: DeliveryStatus,
    pub attempts: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub retry_at: i64,
    #[serde(default)]
    pub failure: Option<CoreFailure>,
}

impl Delivery {
    pub(super) fn new(provider: CloudProvider) -> Self {
        Self {
            provider,
            status: DeliveryStatus::Pending,
            attempts: 0,
            retry_at: 0,
            failure: None,
        }
    }

    /// Failed, and to be tried again at `retry_at`.
    pub(super) fn awaits_retry(&self) -> bool {
        self.status == DeliveryStatus::Pending && self.failure.is_some()
    }

    /// Notes how an attempt ended: well, or with `error`.
    pub(super) fn settle(&mut self, error: Option<&CloudSyncError>) {
        match error {
            None => {
                self.status = DeliveryStatus::Completed;
                self.failure = None;
            }
            Some(CloudSyncError::Stopped) => {
                self.status = DeliveryStatus::Pending;
                self.failure = None;
                self.retry_at = 0;
            }
            // Answered: a retry cannot help, so the provider waits for
            // the app to be updated (`blocked`).
            Some(error @ CloudSyncError::NewerFormat(_)) => {
                self.status = DeliveryStatus::Completed;
                self.failure = Some(CoreFailure::of(error));
            }
            Some(error) => {
                self.status = DeliveryStatus::Pending;
                self.failure = Some(CoreFailure::of(error));
                let delay = backoff::delay(30, 2, 240, self.attempts.saturating_sub(1));
                self.retry_at = app_infra::clock::now().timestamp() + delay;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CloudDeliveryStatus"))]
#[serde(rename_all = "lowercase")]
pub enum DeliveryStatus {
    Pending,
    Running,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CloudVersion {
    pub id: String,
    pub provider: CloudProvider,
    pub saved_at: String,
    pub device: String,
}

/// One row of the restore list: a recovery point every cloud holding it
/// shares, so the same one on iCloud and Google Drive is listed once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CloudHistoryEntry {
    /// Restores this version (from the newest cloud copy that listed it).
    pub id: String,
    pub saved_at: String,
    /// The device that saved it: its name, or its kind (`Mac`, `Windows`,
    /// `iPhone`, `Android`) for a device that gave none.
    pub device: String,
    pub providers: Vec<CloudProvider>,
}

/// What restoring a version would do, for the person to decide on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RestorePreview {
    pub changes: RestoreChanges,
    /// This device holds edits no cloud backup has, so restoring over them
    /// cannot be undone from the list.
    pub unsaved: bool,
}
