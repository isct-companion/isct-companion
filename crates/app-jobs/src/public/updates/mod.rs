//! Release discovery, check scheduling and update prompts.
use crate::engine::{BackgroundWork, Duty};
use app_infra::http::BoxFuture;
use app_local::store::DataStore;
use app_rules::error::{Coded, ErrorCode};
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, thiserror::Error)]
pub enum AppUpdateError {
    #[error("Invalid application version: {0}")]
    Version(#[from] semver::Error),
    #[error("The release could not be read: {0}")]
    Network(String),
    #[error(transparent)]
    Storage(#[from] app_local::store::DataError),
    #[error("The update checks have not started.")]
    NotStarted,
}

impl Coded for AppUpdateError {
    fn code(&self) -> ErrorCode {
        match self {
            AppUpdateError::Version(_) => ErrorCode::Compatibility,
            AppUpdateError::Network(_) => ErrorCode::Network,
            AppUpdateError::Storage(error) => error.code(),
            AppUpdateError::NotStarted => ErrorCode::Unavailable,
        }
    }

    fn params(&self) -> std::collections::HashMap<String, String> {
        match self {
            Self::Storage(error) => error.params(),
            _ => Default::default(),
        }
    }
}

/// Where each platform's newest installable version is listed. Each listing
/// has one writer and is complete when it appears (decision `approach/mobile-updates-and-sideload`).
#[cfg(any(test, all(not(feature = "demo"), target_os = "android")))]
const DOWNLOADS: &str = "https://github.com/isct-companion/isct-companion/releases/download/";

/// The API Worker serves the signed manifest the desktop release workflow
/// writes once its bundles are attached; the native updater reads the same
/// manifest to install, and the bundles themselves stay on GitHub.
#[cfg(any(test, not(any(target_os = "ios", target_os = "android"))))]
pub const DESKTOP_LISTING: &str = "https://api.isctcomp.app/version/desktop";

/// The API Worker serves the version the Android release workflow writes
/// once its signed APK is attached; the APK itself stays on GitHub.
#[cfg(all(not(feature = "demo"), target_os = "android"))]
const ANDROID_LISTING: &str = "https://api.isctcomp.app/version/android";

/// The API Worker serves the version App Store Connect reports ready for
/// distribution. iPhone and iPad share it.
#[cfg(all(not(feature = "demo"), target_os = "ios"))]
const IOS_LISTING: &str = "https://api.isctcomp.app/version/ios";

#[cfg(any(test, all(not(feature = "demo"), target_os = "ios")))]
const APP_STORE: &str = "https://apps.apple.com/";

#[cfg(any(
    test,
    all(
        not(feature = "demo"),
        not(any(target_os = "ios", target_os = "android"))
    )
))]
const RELEASES_PAGE: &str = "https://github.com/isct-companion/isct-companion/releases/";

/// The release notes every platform's update prompt shows: the API Worker
/// serves `docs/releases/<version>.md` at the release's tag, which the release
/// checks require and the GitHub release body is written from.
#[cfg(any(test, not(feature = "demo")))]
const RELEASE_NOTES: &str = "https://api.isctcomp.app/release-notes";
/// The longest notes file Core reads.
#[cfg(not(feature = "demo"))]
const NOTES_LIMIT: usize = 64 * 1024;

const CHECK_EVERY: Duration = Duration::hours(12);

mod model;
pub use model::{AppRelease, AppUpdate};

#[derive(Default)]
struct Checks {
    running: Option<String>,
    release: Option<AppRelease>,
    /// Kept for this run only: every launch checks again.
    checked_at: Option<DateTime<Utc>>,
    failures: u32,
    retry_at: Option<DateTime<Utc>>,
    /// Cleared when preferences change so a disabled duty can run again.
    off: bool,
    /// The person asked and the running version was current.
    up_to_date: bool,
    /// The person asked and the listing could not be read.
    check_failed: bool,
    /// The version the person saw and set aside; not offered again this run.
    set_aside: Option<String>,
    /// The person asked while a check was already reading.
    asked: bool,
    answered: u64,
    published: AppUpdate,
    #[cfg(all(debug_assertions, not(any(target_os = "ios", target_os = "android"))))]
    fixture: Option<String>,
}

impl Checks {
    fn view(&self, workspace: &Value) -> AppUpdate {
        let release = self.release.clone();
        AppUpdate {
            up_to_date: self.up_to_date && release.is_none(),
            check_failed: self.check_failed,
            prompt: release.as_ref().is_some_and(|release| {
                self.set_aside.as_deref() != Some(&release.version)
                    && prompts(workspace, &release.version)
            }),
            release,
        }
    }

    /// The person saw this answer where they asked for it.
    fn show_where_asked(&mut self) {
        self.up_to_date = self.release.is_none();
        if let Some(release) = &self.release {
            self.set_aside = Some(release.version.clone());
        }
    }
}

pub struct UpdateChecks {
    store: DataStore,
    events: Option<Arc<dyn Fn(AppUpdate) + Send + Sync>>,
    state: Mutex<Checks>,
    flight: tokio::sync::Mutex<()>,
}

impl UpdateChecks {
    pub fn new(store: DataStore, events: Option<Arc<dyn Fn(AppUpdate) + Send + Sync>>) -> Self {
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

    /// Enables the checks for this build; the first is due at once.
    pub fn start(&self, running: String) {
        self.state().running.get_or_insert(running);
    }

    fn publish(&self) -> Result<(), app_local::store::DataError> {
        let workspace = self.store.load_fields(&[])?;
        let update = {
            let mut state = self.state();
            let update = state.view(&workspace);
            state.published = update.clone();
            update
        };
        if let Some(events) = &self.events {
            events(update);
        }
        Ok(())
    }

    #[cfg(all(debug_assertions, not(any(target_os = "ios", target_os = "android"))))]
    pub fn use_fixture(&self, listing: String) {
        self.state().fixture = Some(listing);
    }

    /// A preference can withdraw the prompt (checks off, version skipped).
    pub fn settings_changed(&self) {
        self.state().off = false;
        match self.current() {
            Ok(update) if update != self.state().published => {
                if let Err(error) = self.publish() {
                    app_infra::diagnostics::report("app-update", &error);
                }
            }
            Ok(_) => {}
            Err(error) => app_infra::diagnostics::report("app-update", &error),
        }
    }

    pub fn current(&self) -> Result<AppUpdate, app_local::store::DataError> {
        let workspace = self.store.load_fields(&[])?;
        Ok(self.state().view(&workspace))
    }

    /// "Later": `version` is not offered again until the next launch.
    pub fn set_aside(&self, version: String) -> Result<(), app_local::store::DataError> {
        self.state().set_aside = Some(version.trim_start_matches('v').to_owned());
        self.publish()
    }

    /// Concurrent checks share one read. A check the person started shows its
    /// answer where they asked, so it never opens the prompt. A listing that
    /// cannot be read, missing included, is never taken for "up to date": the
    /// last result stands and the next check follows the shared backoff.
    pub async fn check(&self, manual: bool) -> Result<(), AppUpdateError> {
        let (running, source, seen) = {
            let mut state = self.state();
            let running = state.running.clone().ok_or(AppUpdateError::NotStarted)?;
            state.asked |= manual;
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
        let found = fetch(&running, source).await;
        let now = app_infra::clock::now();
        let failure = {
            let mut state = self.state();
            let asked = std::mem::take(&mut state.asked);
            match found {
                Ok(release) => {
                    state.release = release;
                    state.up_to_date = false;
                    state.check_failed = false;
                    state.checked_at = Some(now);
                    state.failures = 0;
                    state.retry_at = None;
                    state.answered += 1;
                    if asked {
                        state.show_where_asked();
                    }
                    None
                }
                Err(error) => {
                    state.failures += 1;
                    state.retry_at = Some(now + app_rules::freshness::backoff(state.failures));
                    // The person hears their check failed; an automatic
                    // failure leaves the last answer as it was.
                    if asked {
                        state.up_to_date = false;
                        state.check_failed = true;
                    }
                    Some(error)
                }
            }
        };
        // A failed automatic read changes nothing the shells show.
        if failure.is_none() || self.current()? != self.state().published {
            self.publish()?;
        }
        failure.map_or(Ok(()), Err)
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
                    app_infra::diagnostics::report("app-update", &error);
                    let mut state = self.state();
                    state.failures += 1;
                    state.retry_at = Some(
                        app_infra::clock::now() + app_rules::freshness::backoff(state.failures),
                    );
                    return;
                }
            }
            if let Err(error) = self.check(false).await {
                app_infra::diagnostics::report("app-update", &error);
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
    let (url, select) = (IOS_LISTING, |listing: &Value, running: &str| {
        mobile_release(listing, running, APP_STORE)
    });
    #[cfg(target_os = "android")]
    let (url, select) = (ANDROID_LISTING, |listing: &Value, running: &str| {
        mobile_release(listing, running, DOWNLOADS)
    });
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    let (url, select) = (_source.as_deref().unwrap_or(DESKTOP_LISTING), desktop_release);
    let listing = read_json(url).await?;
    let Some(mut release) = select(&listing, running)? else {
        return Ok(None);
    };
    release.notes = fetch_release_notes(&release.version).await;
    Ok(Some(release))
}

/// The listed version when it is newer than `running`. A listing without
/// a version was not read, so it cannot say the running one is current.
#[cfg(any(test, not(feature = "demo")))]
fn listed<'a>(listing: &'a Value, running: &str) -> Result<Option<&'a str>, AppUpdateError> {
    let version = listing
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| AppUpdateError::Network("The listing names no version.".into()))?;
    Ok(newer_release(running, version)?.then(|| version.trim_start_matches('v')))
}

/// The desktop manifest's version, offered with its release page. The signed
/// bundle it names is the native updater's to fetch and check.
#[cfg(any(
    test,
    all(
        not(feature = "demo"),
        not(any(target_os = "ios", target_os = "android"))
    )
))]
pub(crate) fn desktop_release(
    listing: &Value,
    running: &str,
) -> Result<Option<AppRelease>, AppUpdateError> {
    Ok(listed(listing, running)?.map(|version| AppRelease {
        version: version.to_owned(),
        url: format!("{RELEASES_PAGE}tag/v{version}"),
        notes: Vec::new(),
    }))
}

/// A phone's listing names where to get the version: the APK on this
/// repository's releases, or the App Store page. Anywhere else is not offered.
#[cfg(any(
    test,
    all(not(feature = "demo"), any(target_os = "ios", target_os = "android"))
))]
pub(crate) fn mobile_release(
    listing: &Value,
    running: &str,
    source: &str,
) -> Result<Option<AppRelease>, AppUpdateError> {
    let Some(version) = listed(listing, running)? else {
        return Ok(None);
    };
    Ok(listing
        .get("url")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with(source))
        .map(|url| AppRelease {
            version: version.to_owned(),
            url: url.to_owned(),
            notes: Vec::new(),
        }))
}

/// The changes a release's notes list, one per item: each `- ` line starts
/// one, and an indented line continues the item above. Anything else (a
/// heading, a blank line) is not a change.
pub fn release_notes(markdown: &str) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    let mut open = false;
    for line in markdown.lines() {
        if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            items.push(item.trim().to_owned());
            open = true;
        } else if open && line.starts_with(char::is_whitespace) && !line.trim().is_empty() {
            if let Some(last) = items.last_mut() {
                last.push(' ');
                last.push_str(line.trim());
            }
        } else {
            open = false;
        }
    }
    items.retain(|item| !item.is_empty());
    items
}

/// Where the notes of `version` are: only a plain release (`1.4.2`) has a
/// tag and a notes file, so nothing else names a path.
#[cfg(any(test, not(feature = "demo")))]
fn notes_url(version: &str) -> Option<String> {
    let version = semver::Version::parse(version.trim_start_matches('v')).ok()?;
    (version.pre.is_empty() && version.build.is_empty())
        .then(|| format!("{RELEASE_NOTES}/{version}.md"))
}

/// What changed in `version`, for the update prompt. Notes that cannot be
/// read leave the prompt without them: they never hold the update back.
#[cfg(not(feature = "demo"))]
async fn fetch_release_notes(version: &str) -> Vec<String> {
    let Some(url) = notes_url(version) else {
        return Vec::new();
    };
    let read = async {
        let response = app_infra::http::client_builder()
            .timeout(std::time::Duration::from_secs(20))
            .user_agent(app_infra::http::USER_AGENT)
            .build()
            .ok()?
            .get(&url)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let bytes = app_infra::http::read_response_limited(response, NOTES_LIMIT)
            .await
            .ok()?;
        String::from_utf8(bytes).ok()
    };
    read.await
        .map(|markdown| release_notes(&markdown))
        .unwrap_or_default()
}

/// A listing. One that is not there yet (404) is a failed read like any
/// other: the release may be published before its listing is.
#[cfg(not(feature = "demo"))]
async fn read_json(url: &str) -> Result<Value, AppUpdateError> {
    let network = |error: reqwest::Error| AppUpdateError::Network(error.to_string());
    let response = app_infra::http::client_builder()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent(app_infra::http::USER_AGENT)
        .build()
        .map_err(network)?
        .get(url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(network)?;
    response
        .error_for_status()
        .map_err(network)?
        .json()
        .await
        .map_err(network)
}

pub(crate) fn newer_release(current: &str, available: &str) -> Result<bool, AppUpdateError> {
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

/// Whether the person's preferences let this version open the prompt.
pub(crate) fn prompts(workspace: &Value, version: &str) -> bool {
    update_checks(workspace) && skipped_version(workspace) != Some(version.trim_start_matches('v'))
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "AppLastInstall"))]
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
    },
}

pub fn last_install(record: &InstallRecord, running: &str) -> Result<LastInstall, AppUpdateError> {
    let version = record.version.clone();
    if !newer_release(running, &record.version)? {
        return Ok(LastInstall::Installed { version });
    }
    Ok(match record.phase {
        InstallPhase::Error => LastInstall::Failed { version },
        _ => LastInstall::Incomplete { version },
    })
}

#[cfg(test)]
#[path = "../../tests/jobs__public__updates.rs"]
mod tests;
