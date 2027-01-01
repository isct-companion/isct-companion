//! Release discovery, check scheduling and update prompts.
mod install;
mod listing;
mod model;

pub use install::{last_install, InstallPhase, InstallRecord, LastInstall};
pub use listing::release_notes;
#[cfg(any(test, not(any(target_os = "ios", target_os = "android"))))]
pub use listing::DESKTOP_LISTING;
pub use model::{AppRelease, AppUpdate};

use crate::engine::{BackgroundWork, Duty};
use app_infra::http::BoxFuture;
use app_local::store::DataStore;
use app_rules::error::{Coded, ErrorCode};
use app_rules::workspace::contracts::Settings;
use chrono::{DateTime, Duration, Utc};
use listing::fetch;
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

const CHECK_EVERY: Duration = Duration::hours(12);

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
    /// Where a development build reads its listing instead.
    #[cfg(all(debug_assertions, not(any(target_os = "ios", target_os = "android"))))]
    fn fixture(&self) -> Option<String> {
        self.fixture.clone()
    }

    #[cfg(not(all(debug_assertions, not(any(target_os = "ios", target_os = "android")))))]
    fn fixture(&self) -> Option<String> {
        None
    }

    /// Takes in what a check found; a failure is handed back.
    fn settle(
        &mut self,
        found: Result<Option<AppRelease>, AppUpdateError>,
        now: DateTime<Utc>,
    ) -> Result<(), AppUpdateError> {
        let asked = std::mem::take(&mut self.asked);
        match found {
            Ok(release) => {
                self.release = release;
                self.up_to_date = false;
                self.check_failed = false;
                self.checked_at = Some(now);
                self.failures = 0;
                self.retry_at = None;
                self.answered += 1;
                if asked {
                    self.show_where_asked();
                }
                Ok(())
            }
            Err(error) => {
                self.back_off(now);
                // The person hears their check failed; an automatic
                // failure leaves the last answer as it was.
                if asked {
                    self.up_to_date = false;
                    self.check_failed = true;
                }
                Err(error)
            }
        }
    }

    fn back_off(&mut self, now: DateTime<Utc>) {
        self.failures += 1;
        self.retry_at = Some(now + app_rules::freshness::backoff(self.failures));
    }

    fn view(&self, settings: &Settings) -> AppUpdate {
        let release = self.release.clone();
        AppUpdate {
            up_to_date: self.up_to_date && release.is_none(),
            check_failed: self.check_failed,
            prompt: release.as_ref().is_some_and(|release| {
                self.set_aside.as_deref() != Some(&release.version)
                    && prompts(settings, &release.version)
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
            let update = state.view(&workspace.settings);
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
        Ok(self.state().view(&workspace.settings))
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
            (running, state.fixture(), state.answered)
        };

        let _flight = self.flight.lock().await;
        if self.state().answered != seen {
            return Ok(());
        }

        // The demo scene is never offered an update, which would show on its
        // screenshots.
        let found = if cfg!(feature = "demo") {
            Ok(None)
        } else {
            fetch(&running, source).await
        };
        let settled = self.state().settle(found, app_infra::clock::now());
        // A failed automatic read changes nothing the shells show.
        if settled.is_ok() || self.current()? != self.state().published {
            self.publish()?;
        }
        settled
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
                Ok(workspace) if !update_checks(&workspace.settings) => {
                    self.state().off = true;
                    return;
                }
                Ok(_) => {}
                Err(error) => {
                    app_infra::diagnostics::report("app-update", &error);
                    self.state().back_off(app_infra::clock::now());
                    return;
                }
            }
            if let Err(error) = self.check(false).await {
                app_infra::diagnostics::report("app-update", &error);
            }
        })
    }
}

/// Whether this device looks for a newer version on its own; absent reads as
/// on. Turned off, only a check the person starts runs.
pub(crate) fn update_checks(settings: &Settings) -> bool {
    settings.app_update_checks != Some(false)
}

pub(crate) fn skipped_version(settings: &Settings) -> Option<&str> {
    let version = settings.skipped_app_version.as_deref()?;
    Some(version.trim_start_matches('v'))
}

/// Whether the person's preferences let this version open the prompt.
pub(crate) fn prompts(settings: &Settings, version: &str) -> bool {
    update_checks(settings) && skipped_version(settings) != Some(version.trim_start_matches('v'))
}

pub fn automatic_updates(settings: &Settings) -> bool {
    settings.automatic_app_updates == Some(true)
}

#[cfg(test)]
#[path = "../../tests/jobs__public__updates.rs"]
mod tests;
