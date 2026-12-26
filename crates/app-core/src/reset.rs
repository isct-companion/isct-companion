//! Clearing this device's data: Settings → "Clear school caches and resync" and
//! "Full reset" (`docs/data-ownership.md`). Cloud copies and other devices are
//! not its to change.
//!
//! A reset is a Core operation with one lease: it closes the planner's
//! admission (which cancels in-flight reads and moves the generation on, so
//! no task leased before the reset can commit afterwards), waits a bounded
//! time for commits already running, clears, reopens admission and only then
//! tells shells the workspace changed. The planner then finds every key
//! missing and reads them again in cold-start order.
//!
//! What each scope deletes is decided here and in `data/reset_store.rs`,
//! following `docs/data-ownership.md`. Only this device is affected: no
//! tombstone is written, so cloud copies and other devices keep their data.
//!
//! A full reset stops cloud sync first and turns every cloud off, so nothing
//! pulls the cleared data back; one that cannot be stopped ends the reset
//! before anything is cleared. A school-cache reset leaves cloud sync running:
//! school caches never enter it, and it only writes user rows this reset keeps.
//!
//! The school caches are the cache and sync tables, emptied whole
//! (`DataStore::rebuild_cache`); a full reset also empties the user tables.
//! User writes need no separate gate.
//! Each database step is one transaction on the store's write connection,
//! so an edit commits wholly before or after it, and every intent is
//! revision-checked: an edit made against the data a full reset removed is
//! refused as a conflict.

use crate::course_files::CourseFiles;
use app_jobs::{
    cloud::{CloudServices, CloudSync, CloudSyncError},
    sync::PlanEngine,
};
use app_local::{
    files::materials::purge_downloads,
    store::{DataError, DataStore, WorkspaceChangeSource},
};
use app_rules::error::{Coded, ErrorCode};
use app_school::session::SchoolSessions;
use futures_util::future::{FutureExt, Shared};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

/// How long a reset waits for commits that already started. A commit still
/// running afterwards belongs to the old generation and is refused by the
/// commit gate, so waiting longer would only delay the reset.
const IDLE_LIMIT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ResetScope {
    /// The data read from the school, to read it again. Can also end the school
    /// pages' sign-in and remove downloaded course files.
    SchoolCaches {
        sign_out_web: bool,
        delete_downloads: bool,
    },
    /// Everything on this device, back to the first launch.
    Everything,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResetReport {
    pub removed_rows: u64,
    pub freed_bytes: u64,
}

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum ResetError {
    /// Another kind of reset is running; this one did not start.
    #[error("Another reset is already running.")]
    Busy,
    /// Cloud sync could not be stopped; nothing was cleared.
    #[error(transparent)]
    Cloud(#[from] CloudSyncError),
    #[error("{0} cannot be reset on this device.")]
    Unsupported(&'static str),
    #[error("Local data could not be cleared: {0}")]
    Storage(String),
    #[error("Saved sign-in data could not be removed: {0}")]
    Credentials(String),
    #[error("Downloaded course files could not be removed: {0}")]
    Files(String),
    #[error("The reset stopped before it finished.")]
    Stopped,
}

impl Coded for ResetError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Busy => ErrorCode::ResetBusy,
            Self::Cloud(error) => error.code(),
            Self::Unsupported(_) => ErrorCode::ResetUnsupported,
            Self::Storage(_) => ErrorCode::Storage,
            Self::Credentials(_) => ErrorCode::ResetCredentials,
            Self::Files(_) => ErrorCode::ResetFiles,
            Self::Stopped => ErrorCode::ResetStopped,
        }
    }
}

impl From<DataError> for ResetError {
    fn from(error: DataError) -> Self {
        Self::Storage(error.to_string())
    }
}

pub(crate) type Flight =
    Shared<futures_util::future::BoxFuture<'static, Result<ResetReport, ResetError>>>;

/// The one reset lease of a Core. A second call with the same scope joins
/// the running reset and receives its result.
#[derive(Default)]
pub(crate) struct ResetLease(Mutex<Option<(ResetScope, Flight)>>);

impl ResetLease {
    /// The running reset of `scope`, or a new one made from `prepare`.
    pub(crate) fn start(
        &self,
        scope: ResetScope,
        prepare: impl FnOnce() -> Result<ResetRun, ResetError>,
    ) -> Result<Flight, ResetError> {
        let mut slot = self.0.lock().map_err(|_| ResetError::Stopped)?;
        // Poll once: if every caller left, the owned task can be finished
        // while the shared future has never observed its result.
        if let Some((running, flight)) = slot
            .as_ref()
            .filter(|(_, flight)| flight.clone().now_or_never().is_none())
        {
            return if *running == scope {
                Ok(flight.clone())
            } else {
                Err(ResetError::Busy)
            };
        }
        let task = tokio::spawn(prepare()?.execute());
        let flight = async move { task.await.unwrap_or(Err(ResetError::Stopped)) }
            .boxed()
            .shared();
        *slot = Some((scope, flight.clone()));
        Ok(flight)
    }

    /// Waits for `flight` and frees the lease it held.
    pub(crate) async fn finish(&self, flight: Flight) -> Result<ResetReport, ResetError> {
        let result = flight.clone().await;
        if let Ok(mut slot) = self.0.lock() {
            if slot
                .as_ref()
                .is_some_and(|(_, running)| running.ptr_eq(&flight))
            {
                *slot = None;
            }
        }
        result
    }
}

/// What a reset of `scope` would remove now (`Core::reset_preview`).
pub(crate) async fn preview(
    store: DataStore,
    files: &CourseFiles,
    scope: ResetScope,
) -> Result<ResetReport, ResetError> {
    let everything = matches!(scope, ResetScope::Everything);
    let root = downloads_folder(scope, files)?;
    blocking(move || {
        let cleared = store.reset_estimate(everything)?;
        let files = match root {
            Some(root) => {
                purge_downloads(&root, false)
                    .map_err(|error| ResetError::Files(error.to_string()))?
                    .bytes
            }
            None => 0,
        };
        Ok(ResetReport {
            removed_rows: cleared.rows,
            freed_bytes: cleared.bytes + files,
        })
    })
    .await
}

/// The course folder, when `scope` removes the files downloaded into it.
pub(crate) fn downloads_folder(
    scope: ResetScope,
    files: &CourseFiles,
) -> Result<Option<PathBuf>, ResetError> {
    let ResetScope::SchoolCaches { delete_downloads: true, .. } = scope else {
        return Ok(None);
    };
    files
        .root()
        .map(Some)
        .map_err(|_| ResetError::Unsupported("Downloaded course files"))
}

pub(crate) struct ResetRun {
    pub(crate) scope: ResetScope,
    pub(crate) store: DataStore,
    pub(crate) engine: Arc<PlanEngine>,
    pub(crate) widgets: Arc<crate::widgets::Publisher>,
    pub(crate) sessions: SchoolSessions,
    pub(crate) anonymous: Option<Arc<crate::course_reviews::Anonymous>>,
    /// The course folder whose downloaded files go.
    pub(crate) downloads: Option<PathBuf>,
    /// The cloud sync to stop first, when a shell attached one.
    pub(crate) cloud: Option<(CloudSync, CloudServices)>,
}

impl ResetRun {
    async fn execute(self) -> Result<ResetReport, ResetError> {
        if let Some((cloud, services)) = &self.cloud {
            cloud.prepare_reset(services.clone()).await?;
        }
        let admission = self.engine.close_admission().await;
        if !self.engine.wait_idle(IDLE_LIMIT).await {
            log::warn!(
                target: "app_core::reset",
                "Commits were still running after {} s; the new generation refuses them",
                IDLE_LIMIT.as_secs()
            );
        }
        if let Err(error) = self.widgets.pause_and_clear() {
            app_infra::diagnostics::report("widgets", &error);
            self.widgets.resume();
            return Err(ResetError::Files(error.to_string()));
        }
        let result = self.clear().await;
        self.widgets.resume();
        drop(admission);
        // Announced even after a later step failed: a database step may
        // already have committed.
        self.store.announce(WorkspaceChangeSource::Reset);
        match &result {
            Ok(report) => log::info!(
                target: "app_core::reset",
                "Reset removed {} rows and about {} bytes",
                report.removed_rows,
                report.freed_bytes
            ),
            Err(error) => log::warn!(target: "app_core::reset", "Reset failed: {error}"),
        }
        result
    }

    async fn clear(&self) -> Result<ResetReport, ResetError> {
        let everything = matches!(self.scope, ResetScope::Everything);
        let store = self.store.clone();
        let cleared = blocking(move || {
            Ok(if everything {
                store.clear_everything()
            } else {
                store.clear_school_caches()
            }?)
        })
        .await?;
        let mut report = ResetReport {
            removed_rows: cleared.rows,
            freed_bytes: cleared.bytes,
        };
        if let Some(root) = self.downloads.clone() {
            let removed = blocking(move || {
                purge_downloads(&root, true).map_err(|error| ResetError::Files(error.to_string()))
            })
            .await?;
            report.freed_bytes += removed.bytes;
        }
        // Core's sessions and the LMS token are school caches: the next
        // read signs in again. A full reset is the first-launch state, so the
        // web view's school cookies and the saved credentials go too, once
        // every operation of both accounts has ended.
        let sign_out_web = match self.scope {
            ResetScope::SchoolCaches { sign_out_web, .. } => sign_out_web,
            ResetScope::Everything => true,
        };
        self.sessions
            .reset(sign_out_web, everything)
            .await
            .map_err(|error| ResetError::Credentials(error.to_string()))?;
        // An identity synchronized through iCloud Keychain stays there; this
        // device forgets it.
        if let Some(anonymous) = self.anonymous.clone().filter(|_| everything) {
            blocking(move || {
                anonymous
                    .forget_on_device()
                    .map_err(|error| ResetError::Credentials(error.to_string()))
            })
            .await?;
        }
        Ok(report)
    }
}

/// Database, vault and file work runs on a blocking worker.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ResetError> + Send + 'static,
) -> Result<T, ResetError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| ResetError::Stopped)?
}

#[cfg(test)]
#[path = "tests/reset.rs"]
mod tests;
