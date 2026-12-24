//! What a shell tells Core about its life and the clock (hints, wake-ups, OS
//! background time) and what it can read back of the background work.
use super::Core;
#[cfg(feature = "mobile-reminders")]
use app_jobs::reminders::{ReminderError, ReminderPort};
use app_jobs::{
    engine::{OpportunityEnd, WakeDirective},
    exports::SchedulerError,
    public::updates::{AppUpdate, AppUpdateError},
    runtime::RuntimeError,
    school::Hint,
    status::SyncSnapshot,
};
use app_local::store::DataError;
#[cfg(feature = "mobile-reminders")]
use std::sync::Arc;

impl Core {
    /// A shell fact or intent for the sync planner. Never blocks.
    pub fn sync_hint(&self, hint: Hint) {
        #[cfg(not(feature = "demo"))]
        if let Hint::Network { network } = &hint {
            self.sessions.network(*network);
        }
        if matches!(hint, Hint::Foreground | Hint::Resume) {
            self.widgets.returned();
            #[cfg(feature = "mobile-reminders")]
            self.refresh_reminder_port();
        }
        // The same fact tells the school web whether its page is seen.
        if let Hint::Foreground | Hint::Background = hint {
            if let Ok(browser) = self.school_browser() {
                browser.app_focus(hint == Hint::Foreground);
            }
        }
        self.sync.hint(hint);
    }

    /// What sync is doing now. The same value is sent as `sync-snapshot`
    /// whenever it changes; shells read this on start and after a missed
    /// event.
    pub async fn sync_snapshot(&self) -> SyncSnapshot {
        self.sync.snapshot()
    }

    /// When Core next has work, as last published (`wake-directive`).
    pub fn wake_directive(&self) -> WakeDirective {
        self.sync.wake_directive()
    }

    /// Every directive from now on, for a timer in this process.
    pub fn wake_directives(&self) -> tokio::sync::watch::Receiver<WakeDirective> {
        self.sync.wake_directives()
    }

    /// The shell's timer for directive `revision` fired. Never blocks.
    pub fn deadline_reached(&self, revision: u64) -> bool {
        self.sync.deadline_reached(revision)
    }

    /// An OS background opportunity (iOS BGTask, Android WorkManager) of at
    /// most `budget`: Core reads what is due (signing in over HTTP when a
    /// session needs it) if `network` allows, runs the local duties, and
    /// waits until all of that is quiet or the budget ends. The budget
    /// covers everything the opportunity starts. Then it ends as
    /// [`Self::end_background_opportunity`] does. Returns whether Core went
    /// quiet in time.
    pub async fn background_opportunity(
        &self,
        id: String,
        budget: std::time::Duration,
        network: bool,
    ) -> bool {
        self.sync.begin_opportunity(id.clone(), network);
        let quiet = self.sync.wait_quiet(budget).await;
        self.end_background_opportunity(&id, OpportunityEnd::Finished);
        quiet
    }

    /// Ends opportunity `id`, also when the OS takes the time back early.
    /// Unless the app came to the front meanwhile, no new read starts, the
    /// reads it started stop (what they leave stays wanted), and a sign-in
    /// under way ends; local commits finish.
    pub fn end_background_opportunity(&self, id: &str, reason: OpportunityEnd) {
        if self.sync.end_opportunity(id, reason) {
            self.sessions.suspend();
        }
    }

    #[cfg(feature = "mobile-reminders")]
    pub fn attach_reminder_port(&self, port: Arc<dyn ReminderPort>) -> Result<(), ReminderError> {
        self.reminders.attach_mobile(port)?;
        self.sync.duties_changed();
        Ok(())
    }

    /// The OS may have changed permission or discarded scheduled reminders.
    #[cfg(feature = "mobile-reminders")]
    pub fn refresh_reminder_port(&self) {
        if self.reminders.mobile_changed() {
            self.sync.duties_changed();
        }
    }

    /// Runs one of the person's scheduled tasks now.
    pub async fn run_scheduled(
        &self,
        id: String,
    ) -> Result<Result<String, SchedulerError>, RuntimeError> {
        self.runtime.run_scheduled(&self.store, id).await
    }

    pub fn start_app_updates(&self, running: String) {
        self.app_updates.start(running);
        self.sync.duties_changed();
    }

    /// A debug desktop build reads a loopback fixture's manifest instead of
    /// the published one, for checking the native updater by hand.
    #[cfg(all(debug_assertions, not(any(target_os = "ios", target_os = "android"))))]
    pub fn use_app_update_fixture(&self, listing: String) {
        self.app_updates.use_fixture(listing);
    }

    pub fn app_update(&self) -> Result<AppUpdate, DataError> {
        self.app_updates.current()
    }

    /// The person closed the prompt for `version` without choosing: it stays
    /// available in Settings and is offered again on the next launch.
    pub fn set_app_update_aside(&self, version: String) -> Result<(), DataError> {
        self.app_updates.set_aside(version)
    }

    /// A manual check bypasses the automatic schedule.
    pub async fn check_app_update(&self) -> Result<(), AppUpdateError> {
        self.app_updates.check(true).await
    }
}
