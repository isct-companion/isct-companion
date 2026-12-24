//! [`Core`], the one object an entry holds: it owns the services, wires them
//! together and answers each call by handing it to the one that does the work.
//! No rule, SQL or protocol is decided here; methods are grouped by subject in
//! the files below, and the features above add their own.

mod background;
mod exams;
mod reads;
mod relay;
mod resets;
mod school;
mod secrets;
mod wiring;

pub use school::CredentialMutationError;

#[cfg(feature = "desktop-workspaces")]
use crate::assignments::workspaces::AssignmentWorkspaces;
#[cfg(feature = "agent")]
use crate::{
    agent_access::{AgentAccess, AgentListener},
    assignments::submissions::Submissions,
    events::CoreEvent,
    presentation::Presentation,
};
use crate::{
    course_files::CourseFiles, events::EventSink, read_models::finder::FinderCache,
    reset::ResetLease, saved_secrets::OwnerGate, widgets, workspace::WorkspaceService,
};
use app_infra::tasks::RuntimeTaskError;
use app_jobs::{
    cloud::CloudServices,
    exports::ScheduledExporter,
    public::updates::UpdateChecks,
    reminders::{NotificationSink, ReminderService},
    runtime::CoreRuntime,
    sync::PlanEngine,
};
use app_local::store::DataStore;
#[cfg(feature = "agent")]
use app_rules::error::{CoreFailure, ErrorCode};
use app_school::{
    browser::SchoolBrowserEngine,
    session::{auth::SchoolAuthService, SchoolSessions},
};
use relay::CoreEvents;
use std::sync::{Arc, Mutex};

/// Where Core keeps the ScienceTokyoExam client once a shell opens it.
#[cfg(not(feature = "demo"))]
type ExamShareSlot = Arc<std::sync::OnceLock<Arc<crate::exam_share::ExamShare>>>;

pub struct Core {
    pub store: DataStore,
    pub runtime: Arc<CoreRuntime>,
    pub auth: Arc<SchoolAuthService>,
    /// Assignment workspaces under the selected course storage root.
    #[cfg(feature = "desktop-workspaces")]
    pub assignment_workspaces: AssignmentWorkspaces,
    pub workspace: WorkspaceService,
    /// The folder of the person's course files, and what works in it.
    pub course_files: CourseFiles,
    reminders: ReminderService,
    /// The campus map's reads over the stored Isct-Data file.
    #[cfg(feature = "campus-map")]
    pub campus_map: crate::campus_map::CampusMapService,
    /// When all background work runs: every network read of school and
    /// reference data, and the deadline duties (`wiring`); `Core::reset`
    /// closes its admission.
    pub(crate) sync: Arc<PlanEngine>,
    /// The LMS writes of assignment submissions, which only agents make.
    #[cfg(feature = "agent")]
    pub(crate) submissions: Submissions,
    /// The desktop's MCP listener as a duty of the engine.
    #[cfg(feature = "agent")]
    agent_access: Arc<AgentAccess>,
    /// How the person gets on in the account form, for an agent that helps.
    #[cfg(feature = "agent")]
    pub(crate) account_setup: crate::agent::setup::AccountSetup,
    /// The school accounts' sign-in and sessions, owned by Core.
    sessions: SchoolSessions,
    /// The ScienceTokyoExam client once a shell opened it with its ports;
    /// maintenance cleans its file cache.
    #[cfg(not(feature = "demo"))]
    exam_share: ExamShareSlot,
    school_browser: Mutex<Option<SchoolBrowserEngine>>,
    hand_in_uploads: Arc<app_school::moodle::HandInUploads>,
    /// The shell's device check in front of saved secrets.
    owner_gate: OwnerGate,
    events: Option<Arc<CoreEvents>>,
    reset_lease: ResetLease,
    finder: FinderCache,
    widgets: Arc<widgets::Publisher>,
    app_updates: Arc<UpdateChecks>,
    /// Campus print sends wait here for the one before them
    /// (`Core::campus_print`).
    #[cfg(all(
        feature = "campus-printer",
        any(windows, target_os = "android", target_os = "ios")
    ))]
    pub(crate) campus_print_turn: Arc<tokio::sync::Mutex<()>>,
}

/// The shell's ports for Core's deadline duties (`Core::attach_ports`).
#[derive(Default)]
pub struct PlatformPorts {
    pub exporter: Option<Arc<dyn ScheduledExporter>>,
    pub notifications: Option<Arc<dyn NotificationSink>>,
    pub cloud: Option<CloudServices>,
}

impl Drop for Core {
    fn drop(&mut self) {
        // The sync driver holds the engine; it ends once its tasks close.
        self.sync.stop();
    }
}

impl Core {
    /// The network starts as `Unknown`; shells send `Hint::Network`.
    pub fn new(store: DataStore, auth: Arc<SchoolAuthService>) -> Self {
        Self::build(store, auth, None)
    }

    pub fn with_events(
        store: DataStore,
        auth: Arc<SchoolAuthService>,
        events: Arc<dyn EventSink>,
    ) -> Self {
        Self::build(store, auth, Some(events))
    }

    /// The shell's ports for the deadline duties, attached once: the
    /// scheduled-export port, direct local notifications and the cloud providers.
    pub fn attach_ports(&self, ports: PlatformPorts) {
        if let Some(exporter) = ports.exporter {
            self.runtime.attach_exporter(exporter);
        }
        if let Some(notifications) = ports.notifications {
            self.reminders.attach(notifications);
        }
        if let (Some(cloud), Some(sync)) = (ports.cloud, self.runtime.cloud()) {
            sync.attach(cloud);
        }
        self.sync.duties_changed();
    }

    /// The desktop's MCP listener, which Core starts and stops to match the
    /// "Allow local agents" setting.
    #[cfg(feature = "agent")]
    pub fn attach_agent_listener(&self, listener: Arc<dyn AgentListener>) {
        self.agent_access.attach(listener);
        self.sync.duties_changed();
    }

    /// Has the app come forward and show `presentation`.
    #[cfg(feature = "agent")]
    pub(crate) fn present(&self, presentation: Presentation) -> Result<(), CoreFailure> {
        let events = self.events.as_ref().ok_or_else(|| {
            CoreFailure::new(ErrorCode::Unavailable, "the app has no window to show")
        })?;
        events
            .emit(CoreEvent::Present(presentation))
            .map_err(|error| CoreFailure::of(&error))
    }

    /// Records a cold background start before a mobile shell starts the driver.
    pub fn prepare_background_start(&self) {
        self.sync.prepare_background_start();
    }

    /// Starts the sync driver on the shell's runtime. A hint from inside a
    /// runtime starts it too.
    pub fn start(&self, handle: &tokio::runtime::Handle) -> Result<(), RuntimeTaskError> {
        self.sync.start(handle)
    }

    /// The OS is about to suspend the process: no new keys are leased, and
    /// a sign-in under way stops (a password already sent waits out its
    /// pause, never resent at once).
    pub async fn suspend(&self) {
        self.sessions.suspend();
        self.runtime.suspend().await;
    }

    pub async fn shutdown(&self) {
        #[cfg(feature = "agent")]
        self.agent_access.detach();
        self.reminders.shutdown().await;
        // Reads stop before the sessions they read with. The cloud pass is one
        // of the driver's tasks, and only cloud sync ends a request under way.
        let cloud = async {
            if let Some(cloud) = self.runtime.cloud() {
                cloud.shutdown().await;
            }
        };
        tokio::join!(self.sync.shutdown(), cloud);
        if let Ok(browser) = self.school_browser() {
            browser.shutdown().await;
        }
        self.sessions.shutdown().await;
        self.runtime.shutdown().await;
        if let Some(events) = &self.events {
            events.clear();
        }
    }

    pub fn sessions(&self) -> &SchoolSessions {
        &self.sessions
    }
}

#[cfg(test)]
#[path = "../tests/facade.rs"]
mod tests;
