//! Release discovery, check scheduling and update prompts.
use crate::{
    data::DataStore,
    events::CoreEvent,
    net::BoxFuture,
    plan::{BackgroundWork, Duty},
    ports::EventSink,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, thiserror::Error)]
pub enum AppUpdateError {
    #[error("Invalid application version: {0}")]
    Version(#[from] semver::Error),
    #[error("The release could not be read: {0}")]
    Network(String),
    #[error(transparent)]
    Storage(#[from] crate::data::DataError),
    #[error("The update checks have not started.")]
    NotStarted,
}

#[cfg(any(test, not(target_os = "ios")))]
pub(crate) const RELEASE_API: &str =
    "https://api.github.com/repos/isct-companion/isct-companion/releases/latest";

/// The App Store's record of this app in the Japanese storefront, where it
/// is listed (`approach/app-store-github-release`); iPhone and iPad share it.
#[cfg(target_os = "ios")]
pub(crate) const APP_STORE_LOOKUP: &str =
    "https://itunes.apple.com/lookup?bundleId=app.isctcompanion&country=jp";

#[cfg(any(test, not(any(target_os = "ios", target_os = "android"))))]
const RELEASES_PAGE: &str = "https://github.com/isct-companion/isct-companion/releases/";

const CHECK_EVERY: Duration = Duration::hours(12);
const CHECK_RETRY: Duration = Duration::hours(1);
const RECORD_FILE: &str = "app-update.json";

mod model;
pub use model::{AppRelease, AppUpdate};

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    checked_at: Option<DateTime<Utc>>,
    release: Option<AppRelease>,
}

#[derive(Default)]
struct Checks {
    running: Option<String>,
    record: Record,
    /// Cleared when preferences change so a disabled duty can run again.
    off: bool,
    retry_at: Option<DateTime<Utc>>,
    manual: bool,
    manual_pending: bool,
    answered: u64,
    #[cfg(all(debug_assertions, not(any(target_os = "ios", target_os = "android"))))]
    fixture: Option<String>,
}

impl Checks {
    fn view(&self, workspace: &Value) -> AppUpdate {
        let release = self.record.release.clone();
        AppUpdate {
            up_to_date: self.manual && release.is_none(),
            prompt: release
                .as_ref()
                .is_some_and(|release| prompts(workspace, &release.version, self.manual)),
            release,
        }
    }
}

pub(crate) struct UpdateChecks {
    store: DataStore,
    events: Option<Arc<dyn EventSink>>,
    state: Mutex<Checks>,
    flight: tokio::sync::Mutex<()>,
}

impl UpdateChecks {
    pub(crate) fn new(store: DataStore, events: Option<Arc<dyn EventSink>>) -> Self {
        Self {
            store,
            events,
            state: Mutex::default(),
            flight: tokio::sync::Mutex::new(()),
        }
    }

    fn state(&self) -> MutexGuard<'_, Checks> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn save(&self, record: &Record) -> std::io::Result<()> {
        std::fs::create_dir_all(self.store.paths().local(""))?;
        std::fs::write(self.record_path(), serde_json::to_vec(record)?)
    }

    fn record_path(&self) -> std::path::PathBuf {
        self.store.paths().local(RECORD_FILE)
    }

    /// Restore the last offer and enable scheduled checks for this build.
    pub(crate) fn start(&self, running: String, check_on_launch: bool) {
        // All replies, including the cached launch reply, are published in order.
        let Ok(_flight) = self.flight.try_lock() else {
            return;
        };
        if self.state().running.is_some() {
            return;
        }
        let mut record: Record = std::fs::read(self.record_path())
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default();
        let mut state = self.state();
        record.release = record
            .release
            .filter(|release| newer_release(&running, &release.version).unwrap_or(false));
        // Opening the mobile app in front checks for a new release even when
        // the previous launch checked recently. Keep its cached offer visible.
        if check_on_launch {
            record.checked_at = None;
        }
        state.running = Some(running);
        state.record = record;
        drop(state);
        match self.current() {
            Ok(update) => self.publish(update),
            Err(error) => crate::diagnostics::report("app-update", &error),
        }
    }

    fn publish(&self, update: AppUpdate) {
        if let Some(events) = &self.events {
            let _ = events.emit(CoreEvent::AppUpdate(update));
        }
    }

    #[cfg(all(debug_assertions, not(any(target_os = "ios", target_os = "android"))))]
    pub(crate) fn use_fixture(&self, release_api: String) {
        self.state().fixture = Some(release_api);
    }

    pub(crate) fn settings_changed(&self) {
        self.state().off = false;
    }

    pub(crate) fn current(&self) -> Result<AppUpdate, crate::data::DataError> {
        let workspace = self.store.load_fields(&[])?;
        Ok(self.state().view(&workspace))
    }

    /// Concurrent checks share a result. Manual-only checks suppress the prompt.
    pub(crate) async fn check(&self, manual: bool) -> Result<(), AppUpdateError> {
        let (running, source, seen) = {
            let mut state = self.state();
            let running = state.running.clone().ok_or(AppUpdateError::NotStarted)?;
            state.manual_pending |= manual;
            #[cfg(all(debug_assertions, not(any(target_os = "ios", target_os = "android"))))]
            let source = state.fixture.clone();
            #[cfg(not(all(debug_assertions, not(any(target_os = "ios", target_os = "android")))))]
            let source = None;
            (running, source, state.answered)
        };
        let _flight = self.flight.lock().await;
        if self.state().answered != seen {
            return Ok(());
        }
        let found = fetch(&running, source).await.and_then(|release| {
            let workspace = self.store.load_fields(&[])?;
            Ok((release, workspace))
        });
        let now = crate::clock::now();
        let (release, workspace) = match found {
            Ok(answer) => answer,
            Err(error) => {
                let mut state = self.state();
                state.manual_pending = false;
                if !manual {
                    state.retry_at = Some(now + CHECK_RETRY);
                }
                return Err(error);
            }
        };
        let record = Record {
            checked_at: Some(now),
            release,
        };
        if let Err(error) = self.save(&record) {
            crate::diagnostics::report("app-update", &error);
        }
        let update = {
            let mut state = self.state();
            let asked = std::mem::take(&mut state.manual_pending);
            // A manual caller joining an automatic check needs a “current” result
            // when empty; an available release still follows the automatic prompt policy.
            state.manual = manual || (asked && record.release.is_none());
            state.record = record;
            state.retry_at = None;
            state.answered += 1;
            state.view(&workspace)
        };
        self.publish(update);
        Ok(())
    }
}

impl Duty for UpdateChecks {
    fn name(&self) -> &'static str {
        "app-update-check"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Network
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        if cfg!(feature = "demo") {
            return None;
        }
        let state = self.state();
        state.running.as_ref()?;
        if state.off {
            return None;
        }
        state.retry_at.or(Some(
            state
                .record
                .checked_at
                .map_or(DateTime::UNIX_EPOCH, |at| at + CHECK_EVERY),
        ))
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            match self.store.load_fields(&[]) {
                Ok(workspace) if !update_checks(&workspace) => {
                    self.state().off = true;
                    return;
                }
                Ok(_) => {}
                Err(error) => {
                    crate::diagnostics::report("app-update", &error);
                    self.state().retry_at = Some(crate::clock::now() + CHECK_RETRY);
                    return;
                }
            }
            if let Err(error) = self.check(false).await {
                crate::diagnostics::report("app-update", &error);
            }
        })
    }
}

#[cfg(feature = "demo")]
async fn fetch(
    _running: &str,
    _source: Option<String>,
) -> Result<Option<AppRelease>, AppUpdateError> {
    Ok(None)
}

#[cfg(not(feature = "demo"))]
async fn fetch(
    running: &str,
    _source: Option<String>,
) -> Result<Option<AppRelease>, AppUpdateError> {
    #[cfg(target_os = "ios")]
    let (url, accept, select) = (APP_STORE_LOOKUP, "application/json", app_store_release);
    #[cfg(target_os = "android")]
    let (url, accept, select) = (RELEASE_API, "application/vnd.github+json", android_release);
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    let (url, accept, select) = (
        _source.as_deref().unwrap_or(RELEASE_API),
        "application/vnd.github+json",
        desktop_release,
    );
    match read_json(url, accept).await? {
        Some(record) => select(&record, running),
        None => Ok(None),
    }
}

#[cfg(any(test, not(target_os = "ios")))]
fn published_version<'a>(
    release: &'a Value,
    running: &str,
) -> Result<Option<&'a str>, AppUpdateError> {
    let Some(version) = release.get("tag_name").and_then(Value::as_str) else {
        return Ok(None);
    };
    let flag = |key: &str| release.get(key).and_then(Value::as_bool) == Some(true);
    if flag("draft") || flag("prerelease") || !newer_release(running, version)? {
        return Ok(None);
    }
    Ok(Some(version))
}

/// GitHub's latest release for the desktop: a published release newer than
/// `running`. Its signed bundle is the native updater's to fetch and check.
#[cfg(any(test, not(any(target_os = "ios", target_os = "android"))))]
pub(crate) fn desktop_release(
    release: &Value,
    running: &str,
) -> Result<Option<AppRelease>, AppUpdateError> {
    let Some(version) = published_version(release, running)? else {
        return Ok(None);
    };
    Ok(Some(AppRelease {
        version: version.trim_start_matches('v').to_owned(),
        url: format!("{RELEASES_PAGE}tag/{version}"),
    }))
}

/// Android builds attach the APK after the release is published.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn android_release(
    release: &Value,
    running: &str,
) -> Result<Option<AppRelease>, AppUpdateError> {
    let Some(version) = published_version(release, running)? else {
        return Ok(None);
    };
    let apk = release
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|asset| {
            asset
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| {
                    name.starts_with("IsctCompanion_") && name.ends_with("_android.apk")
                })
        })
        .filter_map(|asset| asset.get("browser_download_url").and_then(Value::as_str))
        .find(|url| {
            url.starts_with("https://github.com/isct-companion/isct-companion/releases/download/")
        });
    Ok(apk.map(|url| AppRelease {
        version: version.trim_start_matches('v').to_owned(),
        url: url.to_owned(),
    }))
}

#[cfg(any(test, target_os = "ios"))]
pub(crate) fn app_store_release(
    lookup: &Value,
    running: &str,
) -> Result<Option<AppRelease>, AppUpdateError> {
    let Some(app) = lookup.pointer("/results/0") else {
        return Ok(None);
    };
    let (Some(version), Some(url)) = (
        app.get("version").and_then(Value::as_str),
        app.get("trackViewUrl").and_then(Value::as_str),
    ) else {
        return Ok(None);
    };
    if !url.starts_with("https://apps.apple.com/") || !newer_release(running, version)? {
        return Ok(None);
    }
    Ok(Some(AppRelease {
        version: version.trim_start_matches('v').to_owned(),
        url: url.to_owned(),
    }))
}

/// A JSON record, or `None` where there is none (404: nothing published).
#[cfg(not(feature = "demo"))]
async fn read_json(url: &str, accept: &str) -> Result<Option<Value>, AppUpdateError> {
    let network = |error: reqwest::Error| AppUpdateError::Network(error.to_string());
    let response = crate::net::client_builder()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent(crate::net::USER_AGENT)
        .build()
        .map_err(network)?
        .get(url)
        .header("Accept", accept)
        .send()
        .await
        .map_err(network)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    response
        .error_for_status()
        .map_err(network)?
        .json()
        .await
        .map(Some)
        .map_err(network)
}

pub fn newer_release(current: &str, available: &str) -> Result<bool, AppUpdateError> {
    let mut current = semver::Version::parse(current.trim_start_matches('v'))?;
    // A development build (`1.1.3-dev.<stamp>`) is built after the release it
    // names, so it compares as that release rather than sorting below it.
    let pre = current.pre.as_str();
    if let Some(dev) = pre.split('.').position(|id| id == "dev") {
        let base = pre.split('.').take(dev).collect::<Vec<_>>().join(".");
        current.pre = semver::Prerelease::new(&base)?;
    }
    Ok(semver::Version::parse(available.trim_start_matches('v'))? > current)
}

/// Whether this device looks for a newer version on its own; absent reads as
/// on. Turned off, only a check the person starts runs.
pub(crate) fn update_checks(workspace: &Value) -> bool {
    workspace
        .pointer("/settings/appUpdateChecks")
        .and_then(Value::as_bool)
        != Some(false)
}

pub(crate) fn skipped_version(workspace: &Value) -> Option<&str> {
    workspace
        .pointer("/settings/skippedAppVersion")
        .and_then(Value::as_str)
        .map(|version| version.trim_start_matches('v'))
}

/// Manual checks show the result in Settings. Only automatic checks can open a prompt.
pub fn prompts(workspace: &Value, version: &str, manual: bool) -> bool {
    !manual
        && update_checks(workspace)
        && skipped_version(workspace) != Some(version.trim_start_matches('v'))
}

pub fn automatic_updates(workspace: &Value) -> bool {
    workspace
        .pointer("/settings/automaticAppUpdates")
        .and_then(Value::as_bool)
        == Some(true)
}

/// What the native installer port records just before the process exits. On
/// Windows the installer runs after exit, so the record stays at `installing`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InstallRecord {
    pub phase: InstallPhase,
    pub version: String,
    pub message: Option<String>,
    pub at: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallPhase {
    Installing,
    Installed,
    Error,
}

/// The previous install attempt, judged against the version now running.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum LastInstall {
    Installed {
        version: String,
    },
    /// The installer was started but this launch is still the old version:
    /// it was blocked, cancelled or failed after the app exited.
    Incomplete {
        version: String,
    },
    Failed {
        version: String,
        message: String,
    },
}

pub fn last_install(record: &InstallRecord, running: &str) -> Result<LastInstall, AppUpdateError> {
    let version = record.version.clone();
    if !newer_release(running, &record.version)? {
        return Ok(LastInstall::Installed { version });
    }
    Ok(match (record.phase, &record.message) {
        (InstallPhase::Error, Some(message)) => LastInstall::Failed {
            version,
            message: message.clone(),
        },
        _ => LastInstall::Incomplete { version },
    })
}

#[cfg(test)]
#[path = "tests/app_updates.rs"]
mod tests;
