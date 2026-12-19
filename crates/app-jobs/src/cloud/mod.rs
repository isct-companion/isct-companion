//! Own the durable cloud sync queue and provider transfers, leaving local transactions to the store.
pub mod credentials;
pub mod document;
mod duty;
pub mod google_drive;
mod journal;
mod restore;

pub use duty::{Cloud, CloudSlot};

use app_infra::oauth::OAuthError;
use app_infra::tasks::{RuntimeTaskError, RuntimeTasks};
use app_local::{
    backup::{BackupError, BackupService},
    store::{RestoreChanges, WorkspaceChangeSource},
};
use app_rules::{
    error::{Coded, CoreFailure, ErrorCode},
    merge::cloud,
};
use document::DocumentError;
use journal::{version, Job, Journal, JournalStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

const REMOTE_TIMEOUT: Duration = Duration::from_secs(45);
const SNAPSHOT_INTERVAL_SECONDS: i64 = 60 * 60;
/// How long after a local change its capture waits for more.
const CAPTURE_DELAY: chrono::Duration = chrono::Duration::seconds(5);
/// Automatic mode asks every provider for other devices' changes at launch,
/// at most this often while the app stays open, and on a return to front
/// that comes at least `FOREGROUND_CHECK_SPACING` after the last check.
const REMOTE_CHECK_INTERVAL: chrono::Duration = chrono::Duration::hours(1);
const FOREGROUND_CHECK_SPACING: chrono::Duration = chrono::Duration::minutes(5);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloudProvider {
    GoogleDrive,
    Icloud,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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

/// A cloud copy's backup format and the one this build reads and writes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatMismatch {
    pub found: u64,
    pub supported: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudVersion {
    pub id: String,
    pub provider: CloudProvider,
    pub saved_at: String,
    pub device: String,
    #[serde(default)]
    pub version: String,
}

/// One row of the restore list: a version every cloud holding it shares, so
/// the same copy on iCloud and Google Drive is listed once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
#[serde(rename_all = "camelCase")]
pub struct RestorePreview {
    pub changes: RestoreChanges,
    /// This device holds edits no cloud backup has, so restoring over them
    /// cannot be undone from the list.
    pub unsaved: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Upload,
    Pull,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub provider: CloudProvider,
    pub status: DeliveryStatus,
    pub attempts: u32,
    pub retry_at: i64,
    #[serde(default)]
    pub failure: Option<CoreFailure>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryStatus {
    Pending,
    Running,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub direction: Direction,
    pub version: String,
    pub created_at: String,
    pub deliveries: Vec<Delivery>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    pub syncing: bool,
    #[serde(default)]
    pub automatic: bool,
    #[serde(default)]
    pub local_version: String,
    pub providers: Vec<ProviderState>,
    pub versions: Vec<CloudVersion>,
    /// The restore list, newest first: `versions` merged across clouds and
    /// thinned by the history retention rule. Derived for readers only.
    #[serde(default)]
    pub history: Vec<CloudHistoryEntry>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    /// A cloud is on, every one that is holds this device's content and no
    /// transfer is unfinished: nothing here is missing from the restore list.
    /// Derived for readers only.
    #[serde(default)]
    pub uploaded: bool,
}

/// Merges each version the clouds list into one entry, newest first, and
/// leaves out what `backup::retention` would drop at `now`, so the list
/// already matches what the next upload keeps.
pub(crate) fn history(
    versions: &[CloudVersion],
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<CloudHistoryEntry> {
    let saved =
        |version: &CloudVersion| chrono::DateTime::parse_from_rfc3339(&version.saved_at).ok();
    let mut sorted = versions.iter().collect::<Vec<_>>();
    sorted.sort_by_key(|version| std::cmp::Reverse(saved(version)));
    let mut entries: Vec<(&str, CloudHistoryEntry)> = Vec::new();
    for version in sorted {
        let key = if version.version.is_empty() {
            version.id.as_str()
        } else {
            version.version.as_str()
        };
        match entries.iter_mut().find(|(seen, _)| *seen == key) {
            Some((_, entry)) => {
                if !entry.providers.contains(&version.provider) {
                    entry.providers.push(version.provider);
                }
            }
            None => entries.push((
                key,
                CloudHistoryEntry {
                    id: version.id.clone(),
                    saved_at: version.saved_at.clone(),
                    device: document::device_label(&version.device),
                    providers: vec![version.provider],
                },
            )),
        }
    }
    let expired = app_rules::workspace::retention::expired(
        entries.iter().map(|(_, entry)| entry.saved_at.as_str()),
        now,
    );
    entries
        .into_iter()
        .enumerate()
        .filter(|(index, _)| expired.binary_search(index).is_err())
        .map(|(_, (_, entry))| entry)
        .collect()
}

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum CloudSyncError {
    #[error("{0}")]
    Storage(String),
    #[error("{0}")]
    Compatibility(String),
    /// A newer build wrote the cloud copy. Retrying cannot help, so the
    /// provider waits until this app is updated (`ProviderState::blocked`).
    #[error("The cloud copy was saved by a newer version of the app (backup format {}; this one uses {}). Update the app to sync.", .0.found, .0.supported)]
    NewerFormat(FormatMismatch),
    /// An older build wrote the cloud copy; the sync replaces it at once
    /// (`CloudWorkspaceFile::outdated`). Never left as a result.
    #[error("The cloud copy was written by an older version of the app.")]
    OlderFormat,
    /// The provider's read or write failed.
    #[error(transparent)]
    Document(DocumentError),
    /// A pull the person asked for found no copy on that cloud.
    #[error("No cloud copy exists yet.")]
    NoCopy,
    #[error("This build does not sync with that cloud.")]
    UnsupportedProvider,
    #[error("Sync interrupted or timed out; the saved task will retry.")]
    Interrupted,
    #[error("Sign-in was cancelled.")]
    Cancelled,
    #[error("The cloud sync service has stopped.")]
    Stopped,
    #[error("Cloud sync worker failed; the saved task will retry.")]
    Task(#[source] RuntimeTaskError),
    #[error("Cloud storage worker failed; the saved task will retry.")]
    StorageTask(#[source] RuntimeTaskError),
}

impl Coded for CloudSyncError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Storage(_) => ErrorCode::Storage,
            Self::Compatibility(_) | Self::NewerFormat(_) | Self::OlderFormat => {
                ErrorCode::CloudFormat
            }
            Self::Document(error) => error.code(),
            Self::NoCopy => ErrorCode::CloudCopyMissing,
            Self::UnsupportedProvider => ErrorCode::Unavailable,
            Self::Interrupted | Self::Task(_) | Self::StorageTask(_) => ErrorCode::CloudRetrying,
            Self::Stopped => ErrorCode::Stopped,
            Self::Cancelled => ErrorCode::Cancelled,
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::Document(error) => error.params(),
            _ => HashMap::new(),
        }
    }
}

/// A sign-in the person closed is no failure of the provider.
impl From<OAuthError> for CloudSyncError {
    fn from(error: OAuthError) -> Self {
        match error {
            OAuthError::Cancelled => Self::Cancelled,
            error => Self::Document(error.into()),
        }
    }
}

impl From<RuntimeTaskError> for CloudSyncError {
    fn from(error: RuntimeTaskError) -> Self {
        match error {
            RuntimeTaskError::Stopped => Self::Stopped,
            other => Self::Task(other),
        }
    }
}

pub type CloudFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, CloudSyncError>> + Send + 'a>>;

pub trait CloudTransport: Send + Sync {
    fn disconnect(&self, provider: CloudProvider) -> Result<(), CloudSyncError>;
    fn read_workspace<'a>(&'a self, provider: CloudProvider) -> CloudFuture<'a, Option<Value>>;
    fn merge_and_push<'a>(
        &'a self,
        provider: CloudProvider,
        document: &'a Value,
        device: &'a str,
    ) -> CloudFuture<'a, Value>;
    fn versions<'a>(&'a self, provider: CloudProvider) -> CloudFuture<'a, Vec<CloudVersion>>;
    /// The selected version and current records from the same provider read.
    fn restore_documents<'a>(
        &'a self,
        provider: CloudProvider,
        revision: u64,
    ) -> CloudFuture<'a, (Value, Value)>;
}

/// Signs this device in to a provider that needs it before it can be turned
/// on. Each shell shows its own: the desktop's browser with a loopback
/// redirect, iOS's web session, Android's account prompt.
pub trait CloudSignIn: Send + Sync {
    /// Whether a sign-in is saved; never shows UI.
    fn signed_in(&self, provider: CloudProvider) -> Result<bool, CloudSyncError>;
    /// Fails with [`CloudSyncError::Cancelled`] when the person closes it.
    fn sign_in(&self, provider: CloudProvider) -> CloudFuture<'_, ()>;
}

#[derive(Clone)]
pub struct CloudServices {
    pub backup: BackupService,
    pub transport: Arc<dyn CloudTransport>,
    pub events: Arc<dyn Fn(SyncState) + Send + Sync>,
}

struct Inner {
    journal: JournalStore,
    run: tokio::sync::Mutex<()>,
    tasks: RuntimeTasks,
    pass: Arc<tokio::sync::Semaphore>,
    /// The shell's providers and backup, attached once; the automatic
    /// passes the `PlanEngine` runs use them.
    services: Mutex<Option<CloudServices>>,
    /// When a capture is due: local content changed since the last one,
    /// or this run has not captured yet.
    capture_at: Mutex<Option<chrono::DateTime<chrono::Utc>>>,
    /// The OS took an automatic pass's background time back: it stops
    /// before its next delivery.
    interrupted: std::sync::atomic::AtomicBool,
    remote_check: Mutex<RemoteCheck>,
    /// Told whenever the queue or the switches moved, so the `PlanEngine`
    /// reads `next_due` again.
    on_change: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
}

/// When this process last asked the clouds for other devices' changes, and
/// whether the shell has reported a return to front since.
#[derive(Default)]
struct RemoteCheck {
    last: Option<chrono::DateTime<chrono::Utc>>,
    foreground: bool,
}

#[derive(Clone)]
pub struct CloudSync(Arc<Inner>);

impl CloudSync {
    /// Opens the sync journal at `journal`, a SQLite file.
    pub fn new(
        journal: PathBuf,
        supported: &[CloudProvider],
        authorized: &[CloudProvider],
    ) -> Result<Self, CloudSyncError> {
        Ok(Self(Arc::new(Inner {
            journal: JournalStore::open(journal, supported, authorized)?,
            run: tokio::sync::Mutex::new(()),
            tasks: RuntimeTasks::default(),
            pass: Arc::new(tokio::sync::Semaphore::new(1)),
            services: Mutex::new(None),
            capture_at: Mutex::new(Some(app_infra::clock::now())),
            interrupted: std::sync::atomic::AtomicBool::new(false),
            remote_check: Mutex::new(RemoteCheck::default()),
            on_change: std::sync::OnceLock::new(),
        })))
    }

    /// Set once, where the sync is attached to its engine.
    pub(crate) fn on_change(&self, changed: Box<dyn Fn() + Send + Sync>) {
        let _ = self.0.on_change.set(changed);
    }

    fn due_changed(&self) {
        if let Some(changed) = self.0.on_change.get() {
            changed();
        }
    }

    pub fn state(&self) -> Result<SyncState, CloudSyncError> {
        self.0.journal.read(Journal::public_state)
    }

    /// The shell's cloud ports, for every automatic pass.
    pub fn attach(&self, services: CloudServices) {
        if let Ok(mut slot) = self.0.services.lock() {
            *slot = Some(services);
        }
    }

    pub fn services(&self) -> Option<CloudServices> {
        self.0
            .services
            .lock()
            .ok()
            .and_then(|services| services.clone())
    }

    /// When the next automatic pass is due: at once after a local change,
    /// else at the earliest retry, hourly upload or check for other
    /// devices' changes. `None` without ports, or once stopped.
    pub fn next_due(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        if self.0.tasks.is_closed() {
            return None;
        }
        self.services()?;
        let now = app_infra::clock::now();
        if let Some(at) = self.0.capture_at.lock().ok().and_then(|at| *at) {
            return Some(at);
        }
        let queue = self
            .0
            .journal
            .read(|journal| queue_due(journal, now))
            .ok()
            .flatten();
        let automatic = self.state().map(|state| state.automatic).unwrap_or(false);
        let remote = automatic
            .then(|| {
                self.0
                    .remote_check
                    .lock()
                    .ok()
                    .map(|check| match check.last {
                        None => now,
                        Some(last) if check.foreground => last + FOREGROUND_CHECK_SPACING,
                        Some(last) => last + REMOTE_CHECK_INTERVAL,
                    })
            })
            .flatten();
        [queue, remote].into_iter().flatten().min()
    }

    /// One automatic pass: the queue, then a capture when local content
    /// changed. Overlapping passes coalesce.
    pub async fn run_due(&self) -> Result<(), CloudSyncError> {
        let Some(services) = self.services() else {
            return Ok(());
        };
        let Ok(_permit) = self.0.pass.clone().try_acquire_owned() else {
            return Ok(());
        };
        self.0
            .interrupted
            .store(false, std::sync::atomic::Ordering::Release);
        let service = self.clone();
        let ran = self
            .0
            .tasks
            .run(async move {
                if let Err(error) = service.resume_inner(&services).await {
                    app_infra::diagnostics::report("cloud-sync", &error);
                }
                let now = app_infra::clock::now();
                let due = service
                    .0
                    .capture_at
                    .lock()
                    .ok()
                    .and_then(|mut at| at.take_if(|at| *at <= now))
                    .is_some();
                if due && !service.0.tasks.is_closed() {
                    if let Err(error) = service.capture_inner(&services, true).await {
                        // Tried again on a later pass.
                        service.request_capture();
                        return Err(error);
                    }
                }
                Ok(())
            })
            .await
            .map_err(CloudSyncError::from);
        // An interrupt ends this pass only; manual syncs run on.
        self.0
            .interrupted
            .store(false, std::sync::atomic::Ordering::Release);
        ran?
    }

    /// Stops the automatic pass that runs before its next delivery; the
    /// queue keeps what is left (`Duty::interrupt`).
    pub(crate) fn interrupt(&self) {
        self.0
            .interrupted
            .store(true, std::sync::atomic::Ordering::Release);
    }

    /// Local content changed: a pass a few seconds on captures it, so a
    /// burst of commits makes one capture.
    pub(crate) fn request_capture(&self) {
        let soon = app_infra::clock::now() + CAPTURE_DELAY;
        if let Ok(mut at) = self.0.capture_at.lock() {
            *at = Some(at.map_or(soon, |at| at.min(soon)));
        }
    }

    pub async fn changed(&self, services: CloudServices) -> Result<(), CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move { service.capture_inner(&services, true).await })
            .await?
    }

    async fn provider_result(
        &self,
        services: CloudServices,
        provider: CloudProvider,
        enabled: bool,
        failure: Option<CoreFailure>,
    ) -> Result<SyncState, CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            // The journal serializes this change; an in-flight queue pass
            // must not delay reporting a failed connection.
            .run(
                async move { service.provider_result_inner(&services, provider, enabled, failure) },
            )
            .await?
    }

    /// Turning Google Drive on signs in first. A failed sign-in leaves it off
    /// with the reason; a cancelled one leaves it off without one.
    pub async fn set_enabled(
        &self,
        services: CloudServices,
        provider: CloudProvider,
        enabled: bool,
        sign_in: &dyn CloudSignIn,
    ) -> Result<SyncState, CloudSyncError> {
        // Outside the task scope: a person may take minutes to sign in, and
        // shutdown has nothing to wait for in a half-finished sign-in.
        if enabled && provider == CloudProvider::GoogleDrive && !sign_in.signed_in(provider)? {
            if let Err(error) = sign_in.sign_in(provider).await {
                let reason = (!matches!(error, CloudSyncError::Cancelled))
                    .then(|| CoreFailure::report(&error));
                return self
                    .provider_result(services, provider, false, reason)
                    .await;
            }
        }
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                service
                    .set_enabled_inner(&services, provider, enabled)
                    .await
            })
            .await?
    }

    pub async fn set_automatic(
        &self,
        services: CloudServices,
        automatic: bool,
    ) -> Result<SyncState, CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                service.0.journal.change(|journal| {
                    journal.state.automatic = automatic;
                    journal.observed.clear();
                    Ok(())
                })?;
                service.capture_inner(&services, true).await?;
                // Content already uploaded queues nothing, yet the checks
                // for other devices' changes start or stop here.
                service.due_changed();
                service.state()
            })
            .await?
    }

    pub async fn sync(
        &self,
        services: CloudServices,
        direction: Direction,
    ) -> Result<SyncState, CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                let document = snapshot(&services.backup).await?;
                service.0.journal.change(|journal| {
                    for job in &mut journal.jobs {
                        for delivery in &mut job.task.deliveries {
                            delivery.retry_at = 0;
                        }
                    }
                    journal.request(document, direction)
                })?;
                service.publish(&services)?;
                service.resume_inner(&services).await
            })
            .await?
    }

    /// Replay pending work after startup or a native lifecycle wake. A wake
    /// also makes the next automatic pass check the clouds, at most once
    /// every five minutes.
    pub async fn resume(&self, services: CloudServices) -> Result<SyncState, CloudSyncError> {
        if let Ok(mut check) = self.0.remote_check.lock() {
            check.foreground = true;
        }
        let service = self.clone();
        self.0
            .tasks
            .run(async move { service.resume_inner(&services).await })
            .await?
    }

    /// Finishes a restore already begun, then turns every cloud and the
    /// automatic sync off and forgets what was synced during a reset.
    pub async fn prepare_reset(&self, services: CloudServices) -> Result<(), CloudSyncError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move { service.prepare_reset_inner(&services).await })
            .await?
    }

    pub async fn shutdown(&self) {
        self.0.tasks.close();
        self.0.tasks.wait().await;
        if let Ok(mut services) = self.0.services.lock() {
            *services = None;
        }
        let _ = self.0.journal.change(|journal| {
            journal.recover();
            Ok(())
        });
    }

    // Events are hints; the UI re-reads `cloud_state`, and the sink
    // reports its own delivery failures.
    fn publish(&self, services: &CloudServices) -> Result<(), CloudSyncError> {
        let state = self.state()?;
        (services.events)(state);
        self.due_changed();
        Ok(())
    }

    fn provider_result_inner(
        &self,
        services: &CloudServices,
        provider: CloudProvider,
        enabled: bool,
        failure: Option<CoreFailure>,
    ) -> Result<SyncState, CloudSyncError> {
        self.0.journal.change(|journal| {
            let row = journal
                .state
                .providers
                .iter_mut()
                .find(|row| row.provider == provider)
                .ok_or(CloudSyncError::UnsupportedProvider)?;
            row.enabled = enabled;
            row.failure = failure;
            Ok(())
        })?;
        self.publish(services)?;
        self.state()
    }

    async fn set_enabled_inner(
        &self,
        services: &CloudServices,
        provider: CloudProvider,
        enabled: bool,
    ) -> Result<SyncState, CloudSyncError> {
        if !self
            .state()?
            .providers
            .iter()
            .any(|row| row.provider == provider)
        {
            return Err(CloudSyncError::UnsupportedProvider);
        }
        let _run = self.0.run.lock().await;
        if !enabled {
            services.transport.disconnect(provider)?;
        }
        self.0.journal.change(|journal| {
            if !enabled {
                journal
                    .state
                    .versions
                    .retain(|version| version.provider != provider);
                for job in &mut journal.jobs {
                    job.task
                        .deliveries
                        .retain(|delivery| delivery.provider != provider);
                }
            }
            let row = journal
                .state
                .providers
                .iter_mut()
                .find(|row| row.provider == provider)
                .ok_or(CloudSyncError::UnsupportedProvider)?;
            if enabled && !row.enabled {
                // Turning a provider on is its first copy from this device:
                // the merged data goes up without waiting out the hour.
                journal
                    .uploaded_at
                    .insert(provider, chrono::DateTime::UNIX_EPOCH.to_rfc3339());
                // Someone who turns a cloud on expects it to sync. iCloud
                // starts enabled on its own, so it alone starts nothing.
                journal.state.automatic = true;
            }
            row.enabled = enabled;
            row.failure = None;
            Ok(())
        })?;
        if enabled && self.state()?.automatic {
            let document = snapshot(&services.backup).await?;
            self.0
                .journal
                .change(|journal| journal.enqueue(document, Direction::Upload))?;
        }
        self.publish(services)?;
        self.state()
    }

    async fn capture_inner(
        &self,
        services: &CloudServices,
        schedule: bool,
    ) -> Result<(), CloudSyncError> {
        let service = self.clone();
        let backup = services.backup.clone();
        let changed = blocking(move || service.capture_blocking(&backup, schedule)).await?;
        if changed {
            self.publish(services)?;
        }
        Ok(())
    }

    fn capture_blocking(
        &self,
        backup: &BackupService,
        schedule: bool,
    ) -> Result<bool, CloudSyncError> {
        if self
            .0
            .journal
            .read(|journal| journal.pending_apply.is_some())?
        {
            return Ok(false);
        }
        let document = backup.snapshot().map_err(backup_storage)?;
        let current = version(&document)?;
        if self.0.journal.read(|journal| journal.observed == current)? {
            return Ok(false);
        }
        self.0.journal.change(|journal| {
            if journal.pending_apply.is_some() {
                Ok(false)
            } else {
                journal.observe(document, schedule)
            }
        })
    }

    async fn resume_inner(&self, services: &CloudServices) -> Result<SyncState, CloudSyncError> {
        if self.0.tasks.is_closed() {
            return Err(CloudSyncError::Stopped);
        }
        let Ok(_run) = self.0.run.try_lock() else {
            return self.state();
        };
        let before = self.state()?;
        // Uploads reconcile only when this device changes something, so
        // without this a device that is only read never sees another's edits,
        // and a device with two providers relays only when it is edited.
        if before.automatic && self.remote_check_due()? {
            let document = snapshot(&services.backup).await?;
            self.0
                .journal
                .change(|journal| journal.enqueue(document, Direction::Pull))?;
        }
        let worker = self.clone();
        let worker_services = services.clone();
        let result =
            match tokio::spawn(async move { worker.run_queue(&worker_services).await }).await {
                Ok(result) => result,
                Err(error) => Err(CloudSyncError::Task(error.into())),
            };
        let settled = self.0.journal.change(|journal| {
            journal.recover();
            Ok(())
        });
        // An idle pass writes nothing (no-op journal changes are skipped) and
        // publishes nothing; work in the pass already published its steps.
        let after = self.state()?;
        if settled.is_ok() && after != before {
            let _ = self.publish(services);
        }
        result?;
        settled?;
        Ok(after)
    }

    fn remote_check_due(&self) -> Result<bool, CloudSyncError> {
        let mut check = self
            .0
            .remote_check
            .lock()
            .map_err(|_| CloudSyncError::Storage("Sync clock unavailable".into()))?;
        let now = app_infra::clock::now();
        let due = check.last.is_none_or(|last| {
            let elapsed = now.signed_duration_since(last);
            elapsed >= REMOTE_CHECK_INTERVAL
                || (check.foreground && elapsed >= FOREGROUND_CHECK_SPACING)
        });
        check.foreground = false;
        if due {
            check.last = Some(now);
        }
        Ok(due)
    }

    async fn run_queue(&self, services: &CloudServices) -> Result<(), CloudSyncError> {
        self.finish_apply(services).await?;
        self.0.journal.change(Journal::coalesce_uploads)?;
        let jobs = self.0.journal.read(|journal| journal.jobs.clone())?;
        let now = app_infra::clock::now().timestamp();
        let mut cooling = jobs
            .iter()
            .flat_map(|job| &job.task.deliveries)
            .filter(|delivery| {
                delivery.status == DeliveryStatus::Pending
                    && delivery.failure.is_some()
                    && delivery.retry_at > now
            })
            .map(|delivery| delivery.provider)
            .collect::<std::collections::HashSet<_>>();
        for mut job in jobs {
            if self.0.tasks.is_closed()
                || self
                    .0
                    .interrupted
                    .load(std::sync::atomic::Ordering::Acquire)
            {
                return Err(CloudSyncError::Stopped);
            }
            let now = app_infra::clock::now().timestamp();
            let mut due = Vec::new();
            for delivery in &job.task.deliveries {
                if self.delivery_due(&job, delivery, &cooling, now)? {
                    due.push(delivery.provider);
                }
            }
            if due.is_empty() {
                continue;
            }
            self.0.journal.change(|journal| {
                journal.state.syncing = true;
                Ok(())
            })?;
            self.publish(services)?;
            if job.task.direction == Direction::Upload {
                let providers = self
                    .state()?
                    .providers
                    .into_iter()
                    .filter(|provider| {
                        provider.enabled
                            && (job.manual || provider.blocked.is_none())
                            && !cooling.contains(&provider.provider)
                    })
                    .collect::<Vec<_>>();
                for provider in providers {
                    if let Ok(Some(remote)) = self
                        .remote(
                            services.transport.read_workspace(provider.provider),
                            CloudSyncError::Interrupted,
                        )
                        .await
                    {
                        job.document = cloud::merge(&job.document, &remote);
                    }
                }
                job.task.version = version(&job.document)?;
                self.0.journal.change(|journal| {
                    let saved = journal
                        .jobs
                        .iter_mut()
                        .find(|saved| saved.task.id == job.task.id)
                        .ok_or_else(|| CloudSyncError::Storage("Sync task missing".into()))?;
                    saved.document = job.document.clone();
                    saved.task.version = job.task.version.clone();
                    Ok(())
                })?;
            }
            let mut convergence = job.document.clone();
            let mut delivered = false;
            for delivery in job.task.deliveries.clone() {
                if self.0.tasks.is_closed() {
                    return Err(CloudSyncError::Stopped);
                }
                if !due.contains(&delivery.provider)
                    || cooling.contains(&delivery.provider)
                    || !self
                        .state()?
                        .providers
                        .iter()
                        .any(|provider| provider.provider == delivery.provider && provider.enabled)
                {
                    continue;
                }
                self.0.journal.change(|journal| {
                    journal.state.syncing = true;
                    let delivery = delivery_mut(journal, &job.task.id, delivery.provider)?;
                    delivery.status = DeliveryStatus::Running;
                    delivery.attempts = delivery.attempts.saturating_add(1);
                    delivery.failure = None;
                    Ok(())
                })?;
                self.publish(services)?;
                let outcome = self.deliver(services, &job, delivery.provider).await;
                if let Ok(Some((document, _))) = &outcome {
                    delivered = true;
                    convergence = cloud::merge(&convergence, document);
                }
                let stopped = matches!(&outcome, Err(CloudSyncError::Stopped));
                if outcome.is_err() {
                    cooling.insert(delivery.provider);
                }
                self.record_delivery(&job.task, delivery.provider, outcome)?;
                self.publish(services)?;
                if stopped {
                    return Err(CloudSyncError::Stopped);
                }
            }
            if delivered && job.task.direction == Direction::Upload {
                self.0
                    .journal
                    .change(|journal| journal.enqueue(convergence, Direction::Upload))?;
                if self.state()?.automatic {
                    let latest = snapshot(&services.backup).await?;
                    self.0
                        .journal
                        .change(|journal| journal.enqueue(latest, Direction::Upload))?;
                }
            }
            // An automatic pull that finds this device ahead of a cloud copy
            // (edits from a build that could not reach it) queues the upload;
            // the hourly limit still applies. An explicit Pull never uploads.
            if delivered
                && job.task.direction == Direction::Pull
                && !job.manual
                && self.state()?.automatic
            {
                let latest = snapshot(&services.backup).await?;
                self.0
                    .journal
                    .change(|journal| journal.enqueue(latest, Direction::Upload))?;
            }
        }
        self.0.journal.change(|journal| {
            let mut completed = 0;
            journal.jobs.reverse();
            journal.jobs.retain(|job| {
                if job
                    .task
                    .deliveries
                    .iter()
                    .all(|delivery| delivery.status == DeliveryStatus::Completed)
                {
                    completed += 1;
                    completed <= 10
                } else {
                    true
                }
            });
            journal.jobs.reverse();
            journal
                .state
                .versions
                .sort_by(|left, right| right.saved_at.cmp(&left.saved_at));
            Ok(())
        })
    }

    fn delivery_due(
        &self,
        job: &Job,
        delivery: &Delivery,
        cooling: &std::collections::HashSet<CloudProvider>,
        now: i64,
    ) -> Result<bool, CloudSyncError> {
        if delivery.status == DeliveryStatus::Completed
            || delivery.retry_at > now
            || cooling.contains(&delivery.provider)
        {
            return Ok(false);
        }
        self.0.journal.read(|journal| {
            let Some(provider) = journal
                .state
                .providers
                .iter()
                .find(|row| row.provider == delivery.provider && row.enabled)
            else {
                return false;
            };
            // A newer build's copy waits for an update; only a sync the
            // person starts reads it again.
            if provider.blocked.is_some() {
                return job.manual;
            }
            job.task.direction == Direction::Pull
                || job.manual
                || delivery.attempts > 0
                || (provider.synced_version.as_ref() != Some(&job.task.version)
                    && journal.upload_due(delivery.provider, app_infra::clock::now()))
        })
    }

    /// `Ok(None)`: an automatic pull found no cloud copy, which is not a failure.
    fn record_delivery(
        &self,
        task: &Task,
        provider: CloudProvider,
        result: Result<Option<(Value, Vec<CloudVersion>)>, CloudSyncError>,
    ) -> Result<(), CloudSyncError> {
        let direction = task.direction;
        let task = task.id.as_str();
        match &result {
            Ok(_) => app_infra::diagnostics::info(
                "cloud-sync",
                &format!("{provider:?} confirmed task {task}"),
            ),
            Err(error) => app_infra::diagnostics::report(
                "cloud-sync",
                &format!("{provider:?} task {task}: {error}"),
            ),
        }
        self.0.journal.change(|journal| {
            journal.state.syncing = false;
            let delivery = delivery_mut(journal, task, provider)?;
            match &result {
                Ok(_) => {
                    delivery.status = DeliveryStatus::Completed;
                    delivery.failure = None;
                }
                Err(CloudSyncError::Stopped) => {
                    delivery.status = DeliveryStatus::Pending;
                    delivery.failure = None;
                    delivery.retry_at = 0;
                }
                // Answered: a retry cannot help, so the provider waits for
                // the app to be updated (`blocked`).
                Err(error @ CloudSyncError::NewerFormat(_)) => {
                    delivery.status = DeliveryStatus::Completed;
                    delivery.failure = Some(CoreFailure::of(error));
                }
                Err(error) => {
                    delivery.status = DeliveryStatus::Pending;
                    delivery.failure = Some(CoreFailure::of(error));
                    let delay = app_rules::freshness::backoff::delay(
                        30,
                        2,
                        240,
                        delivery.attempts.saturating_sub(1),
                    );
                    delivery.retry_at = app_infra::clock::now().timestamp() + delay;
                }
            }
            let provider_state = journal
                .state
                .providers
                .iter_mut()
                .find(|state| state.provider == provider)
                .ok_or(CloudSyncError::UnsupportedProvider)?;
            match result {
                Ok(None) => {}
                Ok(Some((document, versions))) => {
                    let now = app_infra::clock::now().to_rfc3339();
                    if direction == Direction::Upload {
                        journal.uploaded_at.insert(provider, now.clone());
                    }
                    provider_state.failure = None;
                    provider_state.blocked = None;
                    provider_state.last_synced_at = Some(now);
                    provider_state.synced_version = Some(version(&document)?);
                    journal
                        .state
                        .versions
                        .retain(|version| version.provider != provider);
                    journal.state.versions.extend(versions);
                }
                Err(CloudSyncError::Stopped) => {}
                Err(error) => {
                    provider_state.failure = Some(CoreFailure::of(&error));
                    if let CloudSyncError::NewerFormat(mismatch) = error {
                        provider_state.blocked = Some(mismatch);
                    }
                }
            }
            Ok(())
        })
    }

    async fn deliver(
        &self,
        services: &CloudServices,
        job: &Job,
        provider: CloudProvider,
    ) -> Result<Option<(Value, Vec<CloudVersion>)>, CloudSyncError> {
        // An older build's copy is replaced at once by this device's data,
        // which counts as current, whichever way the job was going.
        let (remote, outdated) = match self
            .remote(
                services.transport.read_workspace(provider),
                CloudSyncError::Interrupted,
            )
            .await
        {
            Err(CloudSyncError::OlderFormat) => (None, true),
            read => (read?, false),
        };
        // A pull that finds nothing names no workspace.
        if job.task.direction == Direction::Pull && remote.is_none() && !outdated {
            return if job.manual {
                Err(CloudSyncError::NoCopy)
            } else {
                Ok(None)
            };
        }
        let migrate = remote
            .as_ref()
            .and_then(|document| document["schemaVersion"].as_u64())
            .is_some_and(|schema| schema < app_rules::workspace::backup::BACKUP_SCHEMA_VERSION);
        if let Some(document) = remote.as_ref().filter(|_| migrate) {
            self.apply_document(services, document, WorkspaceChangeSource::CloudSync)
                .await?;
        }
        let document = if job.task.direction == Direction::Upload || outdated || migrate {
            let source = if outdated || migrate {
                snapshot(&services.backup).await?
            } else {
                job.document.clone()
            };
            let backup = services.backup.clone();
            let device = blocking(move || backup.device_id().map_err(backup_storage)).await?;
            self.remote(
                services
                    .transport
                    .merge_and_push(provider, &source, &device),
                CloudSyncError::Interrupted,
            )
            .await?
        } else {
            remote.ok_or(CloudSyncError::NoCopy)?
        };
        // Re-read after every remote await. Applying a stale snapshot must not
        // overwrite local edits made while the provider was in flight.
        let latest = snapshot(&services.backup).await?;
        let merged = cloud::merge(&latest, &document);
        self.apply_document(services, &merged, WorkspaceChangeSource::CloudSync)
            .await?;
        self.capture_inner(services, false).await?;
        // History is auxiliary metadata. A failed history listing must not
        // turn an already committed cloud write into another upload attempt.
        let versions = match self
            .remote(
                services.transport.versions(provider),
                CloudSyncError::Interrupted,
            )
            .await
        {
            Ok(versions) => versions,
            Err(error) => {
                app_infra::diagnostics::report("cloud-history", &format!("{provider:?}: {error}"));
                self.state()?
                    .versions
                    .into_iter()
                    .filter(|version| version.provider == provider)
                    .collect()
            }
        };
        Ok(Some((document, versions)))
    }

    async fn remote<T>(
        &self,
        work: CloudFuture<'_, T>,
        timeout_error: CloudSyncError,
    ) -> Result<T, CloudSyncError> {
        tokio::select! {
            _ = self.0.tasks.closed() => Err(CloudSyncError::Stopped),
            result = tokio::time::timeout(REMOTE_TIMEOUT, work) => {
                result.unwrap_or(Err(timeout_error))
            }
        }
    }

    async fn apply_document(
        &self,
        services: &CloudServices,
        document: &Value,
        source: WorkspaceChangeSource,
    ) -> Result<(), CloudSyncError> {
        let validated = document.clone();
        blocking(move || BackupService::validate(&validated).map_err(backup_compatibility)).await?;
        self.0.journal.change(|journal| {
            journal.pending_apply = Some(document.clone());
            Ok(())
        })?;
        self.apply_pending(services, source).await
    }

    /// Replays an apply interrupted before it was recorded as finished.
    async fn finish_apply(&self, services: &CloudServices) -> Result<(), CloudSyncError> {
        self.apply_pending(services, WorkspaceChangeSource::CloudSync)
            .await
    }

    async fn apply_pending(
        &self,
        services: &CloudServices,
        source: WorkspaceChangeSource,
    ) -> Result<(), CloudSyncError> {
        let pending = self
            .0
            .journal
            .read(|journal| journal.pending_apply.clone())?;
        if let Some(document) = pending {
            // Pending commits from a readable older build still need applying.
            if document["schemaVersion"].as_u64().is_some_and(|schema| {
                schema < app_rules::workspace::backup::MIN_BACKUP_SCHEMA_VERSION
            }) {
                return self.0.journal.change(|journal| {
                    journal.pending_apply = None;
                    Ok(())
                });
            }
            let backup = services.backup.clone();
            blocking(move || backup.apply(&document, source).map_err(backup_storage)).await?;
            self.0.journal.change(|journal| {
                journal.pending_apply = None;
                Ok(())
            })?;
        }
        Ok(())
    }

    async fn prepare_reset_inner(&self, services: &CloudServices) -> Result<(), CloudSyncError> {
        let _run = self.0.run.lock().await;
        self.finish_apply(services).await?;
        self.0.journal.change(|journal| {
            journal.state.automatic = false;
            journal.state.syncing = false;
            journal.jobs.clear();
            journal.state.versions.clear();
            journal.observed.clear();
            for provider in &mut journal.state.providers {
                provider.enabled = false;
                provider.synced_version = None;
                provider.failure = None;
                provider.last_synced_at = None;
            }
            Ok(())
        })?;
        self.publish(services)
    }
}

fn delivery_mut<'a>(
    journal: &'a mut Journal,
    task: &str,
    provider: CloudProvider,
) -> Result<&'a mut Delivery, CloudSyncError> {
    journal
        .jobs
        .iter_mut()
        .find(|job| job.task.id == task)
        .and_then(|job| {
            job.task
                .deliveries
                .iter_mut()
                .find(|delivery| delivery.provider == provider)
        })
        .ok_or_else(|| CloudSyncError::Storage("Sync task missing".into()))
}

fn backup_storage(error: BackupError) -> CloudSyncError {
    CloudSyncError::Storage(error.to_string())
}

fn backup_compatibility(error: BackupError) -> CloudSyncError {
    CloudSyncError::Compatibility(error.to_string())
}

async fn snapshot(backup: &BackupService) -> Result<Value, CloudSyncError> {
    let backup = backup.clone();
    blocking(move || backup.snapshot().map_err(backup_storage)).await
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CloudSyncError> + Send + 'static,
) -> Result<T, CloudSyncError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| CloudSyncError::StorageTask(error.into()))?
}

/// When the queue next has a delivery to run: now for one due, else the
/// earliest retry or hourly upload a pending delivery waits for.
fn queue_due(
    journal: &Journal,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let mut next: Option<chrono::DateTime<chrono::Utc>> = None;
    let mut consider = |at: chrono::DateTime<chrono::Utc>| {
        next = Some(next.map_or(at, |next| next.min(at)));
    };
    for job in &journal.jobs {
        for delivery in &job.task.deliveries {
            if delivery.status == DeliveryStatus::Completed {
                continue;
            }
            let Some(provider) = journal
                .state
                .providers
                .iter()
                .find(|row| row.provider == delivery.provider && row.enabled)
            else {
                continue;
            };
            if provider.blocked.is_some() && !job.manual {
                continue;
            }
            if delivery.retry_at > now.timestamp() {
                if let Some(at) = chrono::DateTime::from_timestamp(delivery.retry_at, 0) {
                    consider(at);
                }
            } else if job.task.direction == Direction::Pull || job.manual || delivery.attempts > 0 {
                consider(now);
            } else if provider.synced_version.as_ref() != Some(&job.task.version) {
                consider(
                    journal
                        .upload_due_at(delivery.provider)
                        .unwrap_or(now)
                        .max(now),
                );
            }
        }
    }
    next
}

#[cfg(test)]
#[path = "../tests/jobs__cloud.rs"]
mod tests;
