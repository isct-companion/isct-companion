//! The update checks of every platform: when one is due, where this build's
//! newer releases come from, and whether the update prompt offers one.
//! Native ports only show what Core found and install it.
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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, thiserror::Error)]
pub enum AppUpdateError {
    #[error("Invalid application version: {0}")]
    Version(#[from] semver::Error),
    #[error("The release could not be read: {0}")]
    Network(String),
    #[error("The update checks have not started.")]
    NotStarted,
}

/// GitHub's record of the newest published release, which the desktop and
/// Android read to learn whether there is a newer version.
#[cfg(any(test, not(target_os = "ios")))]
pub(crate) const RELEASE_API: &str =
    "https://api.github.com/repos/isct-companion/isct-companion/releases/latest";

/// The App Store's record of this app in the Japanese storefront, where it
/// is listed (`approach/app-store-github-release`); iPhone and iPad share it.
#[cfg(target_os = "ios")]
pub(crate) const APP_STORE_LOOKUP: &str =
    "https://itunes.apple.com/lookup?bundleId=app.isctcompanion&country=jp";

/// Where the desktop's releases are listed, for a release without its page.
#[cfg(any(test, not(any(target_os = "ios", target_os = "android"))))]
const RELEASES_PAGE: &str = "https://github.com/isct-companion/isct-companion/releases/";

/// An automatic check runs this long after the last one that got an answer.
const CHECK_EVERY: Duration = Duration::hours(12);
/// A check that got no answer is tried again this much later.
const CHECK_RETRY: Duration = Duration::hours(1);
/// Under `local/`: the last check and what it found, this device's own.
const RECORD_FILE: &str = "app-update.json";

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
    /// When a check last got an answer.
    pub checked_at: Option<DateTime<Utc>>,
    /// A release newer than the running version, as that check found it.
    pub release: Option<AppRelease>,
    /// Whether the update prompt offers `release` (`prompts`). A check the
    /// person started shows its release where they started it instead.
    pub prompt: bool,
}

/// What is kept between launches.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    checked_at: Option<DateTime<Utc>>,
    release: Option<AppRelease>,
}

#[derive(Default)]
struct Checks {
    /// The running version, once a shell started the checks.
    running: Option<String>,
    record: Record,
    /// The settings had automatic checks off when last read; a settings
    /// change reads them again.
    off: bool,
    /// When a check that got no answer is tried again.
    retry_at: Option<DateTime<Utc>>,
    /// The last check was the person's.
    manual: bool,
    /// A debug desktop build's loopback fixture instead of GitHub.
    #[cfg(all(debug_assertions, not(any(target_os = "ios", target_os = "android"))))]
    fixture: Option<String>,
}

/// The update checks as a duty of the `PlanEngine`: one every 12 hours while
/// the settings allow it, and the person's own whenever they ask.
pub(crate) struct UpdateChecks {
    store: DataStore,
    events: Option<Arc<dyn EventSink>>,
    state: Mutex<Checks>,
    /// One check at a time: the person's and the duty's never ask together.
    flight: tokio::sync::Mutex<()>,
    /// Checks that got an answer, so one that waited behind another takes
    /// that answer instead of asking again.
    answered: AtomicU64,
}

impl UpdateChecks {
    pub(crate) fn new(store: DataStore, events: Option<Arc<dyn EventSink>>) -> Self {
        Self {
            store,
            events,
            state: Mutex::default(),
            flight: tokio::sync::Mutex::new(()),
            answered: AtomicU64::new(0),
        }
    }

    fn state(&self) -> MutexGuard<'_, Checks> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn record_path(&self) -> std::path::PathBuf {
        self.store.paths().local(RECORD_FILE)
    }

    /// The shell runs `running`: checks may start, from the record of the
    /// last launch. A record that cannot be read counts as no check yet.
    pub(crate) fn start(&self, running: String) {
        let record = std::fs::read(self.record_path())
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default();
        let mut state = self.state();
        state.running = Some(running);
        state.record = record;
    }

    #[cfg(all(debug_assertions, not(any(target_os = "ios", target_os = "android"))))]
    pub(crate) fn use_fixture(&self, release_api: String) {
        self.state().fixture = Some(release_api);
    }

    /// The settings changed: whether checks are on is read again.
    pub(crate) fn settings_changed(&self) {
        self.state().off = false;
    }

    /// What the checks know now, judged against the running version and the
    /// settings.
    pub(crate) fn current(&self) -> Result<AppUpdate, crate::data::DataError> {
        let workspace = self.store.load_fields(&[])?;
        Ok(self.view(&workspace))
    }

    fn view(&self, workspace: &Value) -> AppUpdate {
        let state = self.state();
        let release = state.record.release.clone().filter(|release| {
            state
                .running
                .as_deref()
                .is_some_and(|running| newer_release(running, &release.version).unwrap_or(false))
        });
        AppUpdate {
            checked_at: state.record.checked_at,
            prompt: release
                .as_ref()
                .is_some_and(|release| prompts(workspace, &release.version, state.manual)),
            release,
        }
    }

    /// Asks this platform's source for a newer release now and publishes the
    /// answer. `manual`: the person asked, so the answer is not prompted.
    /// A check that finds another under way waits for it and returns its
    /// answer, published once with the prompt that check decided.
    pub(crate) async fn check(&self, manual: bool) -> Result<AppUpdate, AppUpdateError> {
        let seen = self.answered.load(Ordering::Acquire);
        let _flight = self.flight.lock().await;
        if self.answered.load(Ordering::Acquire) != seen {
            return self
                .current()
                .map_err(|error| AppUpdateError::Network(error.to_string()));
        }
        let (running, source) = {
            let state = self.state();
            let running = state.running.clone().ok_or(AppUpdateError::NotStarted)?;
            #[cfg(all(debug_assertions, not(any(target_os = "ios", target_os = "android"))))]
            let source = state.fixture.clone();
            #[cfg(not(all(debug_assertions, not(any(target_os = "ios", target_os = "android")))))]
            let source = None::<String>;
            (running, source)
        };
        let found = fetch(&running, source).await;
        let now = crate::clock::now();
        let release = match found {
            Ok(release) => release,
            Err(error) => {
                if !manual {
                    self.state().retry_at = Some(now + CHECK_RETRY);
                }
                return Err(error);
            }
        };
        let record = Record {
            checked_at: Some(now),
            release,
        };
        let written = serde_json::to_vec(&record)
            .map_err(|error| error.to_string())
            .and_then(|json| {
                let path = self.record_path();
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                }
                std::fs::write(path, json).map_err(|error| error.to_string())
            });
        if let Err(error) = written {
            crate::diagnostics::report("app-update", &error);
        }
        {
            let mut state = self.state();
            state.record = record;
            state.retry_at = None;
            state.manual = manual;
        }
        self.answered.fetch_add(1, Ordering::Release);
        let workspace = self
            .store
            .load_fields(&[])
            .map_err(|error| AppUpdateError::Network(error.to_string()))?;
        let update = self.view(&workspace);
        if let Some(events) = &self.events {
            let _ = events.emit(CoreEvent::AppUpdate(update.clone()));
        }
        Ok(update)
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

/// This build's source of releases, fixed at build time.
#[cfg(feature = "demo")]
async fn fetch(
    _running: &str,
    _source: Option<String>,
) -> Result<Option<AppRelease>, AppUpdateError> {
    // The demo scene never offers an update.
    Ok(None)
}

#[cfg(all(not(feature = "demo"), target_os = "android"))]
async fn fetch(
    running: &str,
    _source: Option<String>,
) -> Result<Option<AppRelease>, AppUpdateError> {
    match read_json(RELEASE_API, "application/vnd.github+json").await? {
        Some(release) => android_release(&release, running),
        None => Ok(None),
    }
}

#[cfg(all(not(feature = "demo"), target_os = "ios"))]
async fn fetch(
    running: &str,
    _source: Option<String>,
) -> Result<Option<AppRelease>, AppUpdateError> {
    match read_json(APP_STORE_LOOKUP, "application/json").await? {
        Some(lookup) => app_store_release(&lookup, running),
        None => Ok(None),
    }
}

#[cfg(all(
    not(feature = "demo"),
    not(any(target_os = "ios", target_os = "android"))
))]
async fn fetch(
    running: &str,
    source: Option<String>,
) -> Result<Option<AppRelease>, AppUpdateError> {
    let api = source.as_deref().unwrap_or(RELEASE_API);
    match read_json(api, "application/vnd.github+json").await? {
        Some(release) => desktop_release(&release, running),
        None => Ok(None),
    }
}

/// GitHub's latest release for the desktop: a published release newer than
/// `running`. Its signed bundle is the native updater's to fetch and check.
#[cfg(any(test, not(any(target_os = "ios", target_os = "android"))))]
pub(crate) fn desktop_release(
    release: &Value,
    running: &str,
) -> Result<Option<AppRelease>, AppUpdateError> {
    let Some(version) = release.get("tag_name").and_then(Value::as_str) else {
        return Ok(None);
    };
    let flag = |key: &str| release.get(key).and_then(Value::as_bool) == Some(true);
    if flag("draft") || flag("prerelease") || !newer_release(running, version)? {
        return Ok(None);
    }
    Ok(Some(AppRelease {
        version: version.trim_start_matches('v').to_owned(),
        url: format!("{RELEASES_PAGE}tag/{version}"),
    }))
}

/// Reads GitHub's latest-release record for Android: a published release newer
/// than `running` whose APK is attached. A release still waiting for its APK
/// (the Android build attaches it after the release is published) is not
/// offered yet, so nobody is sent to a download that does not exist.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn android_release(
    release: &Value,
    running: &str,
) -> Result<Option<AppRelease>, AppUpdateError> {
    let Some(version) = release.get("tag_name").and_then(Value::as_str) else {
        return Ok(None);
    };
    let flag = |key: &str| release.get(key).and_then(Value::as_bool) == Some(true);
    if flag("draft") || flag("prerelease") || !newer_release(running, version)? {
        return Ok(None);
    }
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

/// The App Store's listing, when it names a version newer than `running`
/// and links to its page on the App Store. No listing (not yet released in
/// the storefront) offers nothing. The listing changes only once Apple
/// releases the version, so nobody is sent to a page still on the old one.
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

/// The release the person chose to skip.
pub(crate) fn skipped_version(workspace: &Value) -> Option<&str> {
    workspace
        .pointer("/settings/skippedAppVersion")
        .and_then(Value::as_str)
        .map(|version| version.trim_start_matches('v'))
}

/// Whether a newer `version` a check found is offered in the update prompt:
/// only a check of its own found it, checks are on and the person did not
/// skip it. What a check the person started finds shows where they started
/// it, prompt or not.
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
