//! One application service owner, shared by native shells and agent adapters.
#[cfg(feature = "agent")]
use crate::agent::AgentService;
use crate::{
    data::{CommitObserver, DataStore, WorkspaceChangeSource},
    jobs::public::AnnouncementBoundary,
    plan::{Hint, Network, OpportunityEnd, PlanEngine, PlanHints, SyncSnapshot, WakeDirective},
    ports::EventSink,
    runtime::{CoreRuntime, RuntimeError},
    scheduler::{ScheduledExporter, SchedulerError},
    workspace::WorkspaceService,
    workspace_changes::{self, Coalescer, WorkspaceChange, COALESCE_WINDOW},
};
use app_school::browser::{
    SchoolBrowser, SchoolBrowserEngine, SchoolBrowserError, SchoolWebEvents,
};
use app_school::session::auth::{
    SchoolAuthError, SchoolAuthProfile, SchoolAuthService, SchoolCredentials, SchoolOtpCode,
};
use app_school::session::{
    SchoolConnectOutcome, SchoolSessionSnapshot, SchoolSessions, WebCookieSeed,
};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

pub struct Core {
    pub store: DataStore,
    pub runtime: Arc<CoreRuntime>,
    pub auth: Arc<SchoolAuthService>,
    #[cfg(feature = "agent")]
    pub agent: AgentService,
    /// Assignment workspaces under the selected course storage root.
    #[cfg(feature = "desktop-workspaces")]
    pub assignment_workspaces: crate::workspaces::AssignmentWorkspaces,
    pub workspace: WorkspaceService,
    /// The folder of the person's course files, and what works in it.
    pub course_files: crate::course_files::CourseFiles,
    pub(crate) reminders: crate::schedule::ReminderService,
    /// The campus map's reads over the stored Isct-Data file.
    #[cfg(feature = "campus-map")]
    pub campus_map: crate::campus_map::CampusMapService,
    /// When all background work runs: every network read of school and
    /// reference data, and the deadline duties (`crate::deadlines`);
    /// `Core::reset` closes its admission.
    pub(crate) sync: Arc<PlanEngine>,
    /// The desktop's MCP listener as a duty of the engine.
    #[cfg(feature = "agent")]
    agent_access: Arc<crate::deadlines::AgentAccess>,
    /// The school accounts' sign-in and sessions, owned by Core.
    sessions: SchoolSessions,
    /// The ScienceTokyoExam client once a shell opened it with its ports;
    /// maintenance cleans its file cache.
    #[cfg(not(feature = "demo"))]
    exam_share: crate::deadlines::ExamShareSlot,
    school_browser: Mutex<Option<Arc<SchoolBrowserEngine>>>,
    /// The shell's device check in front of saved secrets.
    pub(crate) owner_gate: crate::saved_secrets::OwnerGate,
    events: Option<Arc<CoreEvents>>,
    pub(crate) reset_lease: crate::reset::ResetLease,
    finder: crate::course_query::FinderCache,
    pub(crate) widgets: Arc<crate::widgets::Publisher>,
    app_updates: Arc<crate::app_updates::UpdateChecks>,
    /// Campus print sends wait here for the one before them
    /// (`Core::campus_print`).
    #[cfg(all(feature = "campus-printer", any(windows, target_os = "android")))]
    pub(crate) campus_print_turn: Arc<tokio::sync::Mutex<()>>,
}

struct CoreEvents {
    sink: Mutex<Option<Arc<dyn EventSink>>>,
    /// Every event passes the relay below, so the session snapshot reaches the
    /// sync planner once for all shells.
    sync: PlanHints,
    widgets: std::sync::Weak<crate::widgets::Publisher>,
}

#[cfg(not(feature = "demo"))]
struct NoopEvents;

#[cfg(not(feature = "demo"))]
impl EventSink for NoopEvents {
    fn emit(&self, _event: crate::events::CoreEvent) -> Result<(), crate::ports::EventError> {
        Ok(())
    }
}

impl EventSink for CoreEvents {
    fn emit(&self, event: crate::events::CoreEvent) -> Result<(), crate::ports::EventError> {
        if !matches!(
            event,
            crate::events::CoreEvent::SyncSnapshot(_) | crate::events::CoreEvent::WakeDirective(_)
        ) {
            self.sync.observe(&event);
        }
        if matches!(event, crate::events::CoreEvent::SchoolSession(_)) {
            if let Some(widgets) = self.widgets.upgrade() {
                widgets.changed();
            }
        }
        let sink = self
            .sink
            .lock()
            .map_err(|_| crate::ports::EventError::Delivery("Event bridge is unavailable.".into()))?
            .clone();
        let Some(sink) = sink else {
            return Err(crate::ports::EventError::Delivery(
                "Event bridge has stopped.".into(),
            ));
        };
        sink.emit(event)
    }
}

/// Every committed workspace write reaches shells and cloud sync from here,
/// whichever service, executor or agent tool made it.
/// The store owns this observer, so it holds only weak handles to services
/// that hold the store; a strong one would keep the store, and the data
/// folder's lock, alive after Core is gone.
struct StoreChanges {
    events: Option<StoreEvents>,
    runtime: std::sync::Weak<CoreRuntime>,
    /// The deadline services a commit can bring forward.
    reminders: crate::schedule::ReminderChanges,
    reminder_reads: Vec<WorkspaceChange>,
    plan: PlanHints,
    widgets: std::sync::Weak<crate::widgets::Publisher>,
    app_updates: std::sync::Weak<crate::app_updates::UpdateChecks>,
    announcements: std::sync::Weak<AnnouncementBoundary>,
    #[cfg(feature = "agent")]
    agent_access: std::sync::Weak<crate::deadlines::AgentAccess>,
}

struct StoreEvents {
    sink: Arc<CoreEvents>,
    workspace: Arc<Coalescer>,
    /// Catalog commits by year, with the catalog version after each.
    catalog: Arc<Coalescer<u16, u64>>,
}

impl CommitObserver for StoreChanges {
    fn committed(&self, source: WorkspaceChangeSource, seq: u64, tables: &BTreeSet<String>) {
        if let Some(runtime) = self.runtime.upgrade() {
            if workspace_changes::touches_user_data(tables) {
                runtime.request_cloud_capture();
            }
            if tables.contains("scheduled_tasks") {
                runtime.scheduled_tasks_changed();
            }
        }
        if tables.contains("settings") {
            if let Some(app_updates) = self.app_updates.upgrade() {
                app_updates.settings_changed();
                self.plan.duties_changed();
            }
        }
        #[cfg(feature = "agent")]
        if tables.contains("settings") {
            if let Some(agent_access) = self.agent_access.upgrade() {
                agent_access.changed();
                self.plan.duties_changed();
            }
        }
        if tables.contains("announcements") && source != WorkspaceChangeSource::Scheduler {
            if let Some(announcements) = self.announcements.upgrade() {
                announcements.changed();
                self.plan.duties_changed();
            }
        }
        let changes = workspace_changes::changes_for(tables);
        if changes
            .iter()
            .any(|change| crate::jobs::school::inputs::READS.contains(change))
        {
            self.plan.reevaluate();
        }
        if changes
            .iter()
            .any(|change| self.reminder_reads.contains(change))
        {
            self.reminders.changed();
            self.plan.duties_changed();
        }
        if changes
            .iter()
            .any(|change| crate::schedule::widgets::READS.contains(change))
        {
            if let Some(widgets) = self.widgets.upgrade() {
                widgets.changed();
            }
        }
        let Some(events) = &self.events else {
            return;
        };
        if source == WorkspaceChangeSource::UserIntent {
            // The shell that made the intent waits on this event; it is
            // never held back. Events are hints with snapshot recovery; a
            // failed delivery does not undo the committed write.
            let _ = events
                .sink
                .emit(crate::events::CoreEvent::WorkspaceChanged {
                    source,
                    changes: changes.into_iter().collect(),
                    seq,
                });
        } else if !changes.is_empty() {
            events.workspace.push(source, changes);
        }
    }

    /// A download lands department by department, one commit each; the
    /// shell hears it at most once per window and year.
    fn catalog_changed(&self, year: u16, version: u64) {
        if let Some(events) = &self.events {
            events.catalog.push(year, BTreeSet::from([version]));
        }
    }
}

impl CoreEvents {
    fn clear(&self) {
        if let Ok(mut sink) = self.sink.lock() {
            *sink = None;
        }
    }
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

    fn build(
        store: DataStore,
        auth: Arc<SchoolAuthService>,
        events: Option<Arc<dyn EventSink>>,
    ) -> Self {
        let sync = PlanEngine::new(store.clone(), auth.clone(), Network::Unknown);
        let plan_hints = sync.hints();
        let widgets = Arc::new(crate::widgets::Publisher::new(
            store.clone(),
            plan_hints.clone(),
        ));
        sync.register(widgets.clone());
        let events = events.map(|events| {
            Arc::new(CoreEvents {
                sink: Mutex::new(Some(events)),
                sync: plan_hints.clone(),
                widgets: Arc::downgrade(&widgets),
            })
        });
        if let Some(events) = &events {
            sync.set_events(events.clone());
        }
        let runtime = Arc::new(CoreRuntime::new(sync.hints()));
        let reminders = crate::schedule::ReminderService::new(store.clone());
        let app_updates = Arc::new(crate::app_updates::UpdateChecks::new(
            store.clone(),
            events
                .as_ref()
                .map(|events| events.clone() as Arc<dyn EventSink>),
        ));
        sync.register(app_updates.clone());
        let announcements = Arc::new(AnnouncementBoundary::new(store.clone()));
        sync.register(announcements.clone());
        #[cfg(feature = "agent")]
        let agent_access = Arc::new(crate::deadlines::AgentAccess::new(store.clone()));
        // The demo scene has no school network at all: every sign-in ends
        // offline before it sends anything.
        #[cfg(feature = "demo")]
        let school_http = None;
        #[cfg(not(feature = "demo"))]
        let school_http = app_school::hosts::Http::new().ok();
        let sessions = SchoolSessions::new(school_http, auth.clone());
        if let Some(events) = events.clone() {
            sessions.listen(Arc::new(move |snapshot| {
                let _ = events.emit(crate::events::CoreEvent::SchoolSession(snapshot));
            }));
        }
        // Without sessions a course file not already on disk fails to load
        // instead of fetching.
        #[cfg(not(feature = "demo"))]
        runtime.downloads.attach_sessions(sessions.clone());
        let moodle = Arc::new(app_school::moodle::MoodleClient::new(
            auth.clone(),
            sessions.credential_signal(),
        ));
        sync.attach_school(crate::plan::SchoolReaders {
            sessions: sessions.clone(),
            moodle: moodle.clone(),
            kyomu_menu: Default::default(),
        });
        let sync = Arc::new(sync);
        let seq = store.commit_seq_handle();
        store.observe(Arc::new(StoreChanges {
            events: events.clone().map(|events| {
                let sink = events.clone();
                // Delivered after every commit it merges has landed.
                let workspace = Coalescer::new(COALESCE_WINDOW, move |source, changes| {
                    let _ = sink.emit(crate::events::CoreEvent::WorkspaceChanged {
                        source,
                        changes,
                        seq: seq.get(),
                    });
                });
                let sink = events.clone();
                let catalog = Coalescer::new(COALESCE_WINDOW, move |year, versions: Vec<u64>| {
                    let version = versions.last().copied().unwrap_or_default();
                    let _ = sink.emit(crate::events::CoreEvent::CatalogChanged { year, version });
                });
                StoreEvents {
                    sink: events,
                    workspace,
                    catalog,
                }
            }),
            runtime: Arc::downgrade(&runtime),
            reminders: reminders.changes(),
            reminder_reads: crate::schedule::REMINDER_FIELDS.to_vec(),
            plan: plan_hints.clone(),
            widgets: Arc::downgrade(&widgets),
            app_updates: Arc::downgrade(&app_updates),
            announcements: Arc::downgrade(&announcements),
            #[cfg(feature = "agent")]
            agent_access: Arc::downgrade(&agent_access),
        }));
        let course_files =
            crate::course_files::CourseFiles::new(store.clone(), runtime.downloads.clone());
        #[cfg(feature = "desktop-workspaces")]
        let assignment_workspaces =
            crate::workspaces::AssignmentWorkspaces::new(course_files.clone());
        // A ledger that cannot open leaves writes off and reads untouched;
        // the tools answer with the reason.
        #[cfg(feature = "agent")]
        let (lms_submissions, write_grant) =
            app_school::moodle::LmsSubmissions::new(moodle, sessions.clone());
        #[cfg(feature = "agent")]
        let submissions = Arc::new(
            crate::submissions::SubmissionService::open(
                &store,
                assignment_workspaces.clone(),
                Arc::new(lms_submissions),
                write_grant,
                plan_hints.clone(),
                runtime.tasks().clone(),
            )
            .map_err(|error| {
                crate::diagnostics::report("submissions", &error);
                error.to_string()
            }),
        );
        #[cfg(not(feature = "agent"))]
        let _ = moodle;
        // Every deadline of Core, run by the one engine.
        sync.register(Arc::new(crate::deadlines::SessionPauses(sessions.clone())));
        sync.register(Arc::new(crate::deadlines::Reminders(reminders.clone())));
        sync.register(Arc::new(crate::deadlines::Scheduled {
            scheduler: runtime.scheduler(),
            store: store.clone(),
        }));
        sync.register(Arc::new(crate::deadlines::Cloud(runtime.cloud_slot())));
        #[cfg(not(feature = "demo"))]
        let exam_share = crate::deadlines::ExamShareSlot::default();
        let downloads = course_files.clone();
        let cleaners: Vec<crate::deadlines::Cleaner> = vec![
            Box::new(move |_| {
                downloads
                    .clean()
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }),
            #[cfg(feature = "agent")]
            {
                let submissions = submissions.clone();
                Box::new(move |now| match submissions.as_ref() {
                    Ok(submissions) => submissions
                        .maintain(now.timestamp())
                        .map_err(|error| error.to_string()),
                    Err(_) => Ok(()),
                })
            },
            #[cfg(not(feature = "demo"))]
            {
                let exam_share = exam_share.clone();
                Box::new(move |now| {
                    exam_share.get().map_or(Ok(()), |cache| {
                        cache
                            .clean_cached_materials(now.into())
                            .map_err(|error| error.to_string())
                    })
                })
            },
        ];
        sync.register(Arc::new(crate::deadlines::Maintenance::new(
            store.clone(),
            cleaners,
        )));
        #[cfg(feature = "agent")]
        {
            sync.register(agent_access.clone());
            if let Ok(submissions) = submissions.as_ref() {
                sync.register(Arc::new(crate::deadlines::SubmissionChecks(
                    submissions.clone(),
                )));
            }
        }
        #[cfg(feature = "agent")]
        let agent = AgentService::new(
            store.clone(),
            course_files.clone(),
            plan_hints.clone(),
            assignment_workspaces.clone(),
            submissions.clone(),
            #[cfg(debug_assertions)]
            sessions.clone(),
        );
        Self {
            #[cfg(feature = "agent")]
            agent,
            #[cfg(feature = "desktop-workspaces")]
            assignment_workspaces,
            workspace: WorkspaceService::new(store.clone()),
            course_files,
            reminders,
            #[cfg(feature = "campus-map")]
            campus_map: crate::campus_map::CampusMapService::new(store.clone()),
            sync,
            #[cfg(feature = "agent")]
            agent_access,
            sessions,
            #[cfg(not(feature = "demo"))]
            exam_share,
            school_browser: Mutex::new(None),
            owner_gate: Default::default(),
            store,
            auth,
            runtime,
            events,
            reset_lease: Default::default(),
            finder: Default::default(),
            widgets,
            app_updates,
            #[cfg(all(feature = "campus-printer", any(windows, target_os = "android")))]
            campus_print_turn: Default::default(),
        }
    }

    /// A shell fact or intent for the sync planner. Never blocks.
    pub fn sync_hint(&self, hint: Hint) {
        #[cfg(not(feature = "demo"))]
        if let Hint::Network { network } = &hint {
            self.sessions.network(*network);
        }
        if matches!(hint, Hint::Foreground | Hint::Resume) {
            self.widgets.changed();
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

    #[cfg(feature = "mobile-reminders")]
    pub fn attach_reminder_port(
        &self,
        port: Arc<dyn crate::schedule::ReminderPort>,
    ) -> Result<(), crate::schedule::ReminderError> {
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

    /// Open the ScienceTokyoExam client with the shell's vault and, where
    /// the build has an OAuth client, its sign-in port. Its files live in the
    /// data folder's `exam-share`. Once only; if it cannot open, past exams
    /// answer `unavailable` and the rest of the app runs on.
    #[cfg(not(feature = "demo"))]
    pub fn open_exam_share(
        &self,
        vault: Arc<dyn crate::ports::SecretVault>,
        sign_in: Option<crate::exam_share::ExamSignIn>,
        version: String,
    ) {
        let events: Arc<dyn EventSink> = match &self.events {
            Some(events) => events.clone(),
            None => Arc::new(NoopEvents),
        };
        match crate::exam_share::ExamShare::new(
            vault,
            self.store.paths().root().join("exam-share"),
            version,
            sign_in,
            events,
        ) {
            Ok(service) => {
                let _ = self.exam_share.set(Arc::new(service));
            }
            Err(error) => log::error!("[exam-share] could not open: {error}"),
        }
    }

    /// One ScienceTokyoExam action; see `ExamAction`. The demo scene
    /// answers from its own sittings without the service.
    #[cfg(feature = "demo")]
    pub async fn exam_share(
        &self,
        action: crate::exam_share::ExamAction,
        _cancel: tokio_util::sync::CancellationToken,
    ) -> Result<crate::exam_share::ExamAnswer, crate::exam_share::ExamError> {
        crate::exam_share::demo::act(action, &self.store)
    }

    /// One ScienceTokyoExam action; see `ExamAction`.
    #[cfg(not(feature = "demo"))]
    pub async fn exam_share(
        &self,
        action: crate::exam_share::ExamAction,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<crate::exam_share::ExamAnswer, crate::exam_share::ExamError> {
        let service = self
            .exam_share
            .get()
            .ok_or(crate::exam_share::ExamError::Unavailable)?;
        service.act(action, cancel, &self.store).await
    }

    /// The demo scene keeps no downloads: its sample exam is always at hand.
    #[cfg(feature = "demo")]
    pub async fn retain_open_exam(
        &self,
        _id: &str,
        _path: &std::path::Path,
    ) -> Result<bool, crate::exam_share::ExamError> {
        Ok(false)
    }

    /// Keep the already opened exam version for offline use, without contacting
    /// the service. Returns whether the download list changed.
    #[cfg(not(feature = "demo"))]
    pub async fn retain_open_exam(
        &self,
        id: &str,
        path: &std::path::Path,
    ) -> Result<bool, crate::exam_share::ExamError> {
        let service = self
            .exam_share
            .get()
            .ok_or(crate::exam_share::ExamError::Unavailable)?;
        service.retain_open_copy(id, path).await
    }

    /// The demo scene's documents export under their own file names.
    #[cfg(feature = "demo")]
    pub async fn open_exam_export_name(
        &self,
        id: &str,
        _path: &std::path::Path,
    ) -> Result<String, crate::exam_share::ExamError> {
        crate::exam_share::demo::export_name(id)
    }

    /// The file name a copy of the opened exam version is exported under:
    /// the uploader's name, with the validated type's suffix when its own
    /// extension is not one that type allows.
    #[cfg(not(feature = "demo"))]
    pub async fn open_exam_export_name(
        &self,
        id: &str,
        path: &std::path::Path,
    ) -> Result<String, crate::exam_share::ExamError> {
        let service = self
            .exam_share
            .get()
            .ok_or(crate::exam_share::ExamError::Unavailable)?;
        service.open_copy_export_name(id, path).await
    }

    /// Stop every ScienceTokyoExam action in flight, for shutdown.
    #[cfg(not(feature = "demo"))]
    pub fn cancel_exam_share(&self) {
        if let Some(service) = self.exam_share.get() {
            service.cancel();
        }
    }

    /// The desktop's MCP listener, which Core starts and stops to match the
    /// "Allow local agents" setting.
    #[cfg(feature = "agent")]
    pub fn attach_agent_listener(&self, listener: Arc<dyn crate::deadlines::AgentListener>) {
        self.agent_access.attach(listener);
        self.sync.duties_changed();
    }

    /// Schedule VPN session deadlines after the shell attaches the helper port.
    #[cfg(feature = "campus-vpn")]
    pub fn attach_vpn(
        &self,
        service: Arc<crate::vpn::VpnService>,
        listener: Arc<dyn crate::vpn::VpnListener>,
    ) {
        let hints = self.sync.hints();
        service.on_change(Box::new(move || hints.duties_changed()));
        self.sync.register(Arc::new(crate::deadlines::VpnDeadlines {
            service,
            listener,
        }));
        self.sync.duties_changed();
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

    pub fn app_update(&self) -> Result<crate::app_updates::AppUpdate, crate::data::DataError> {
        self.app_updates.current()
    }

    /// The person closed the prompt for `version` without choosing: it stays
    /// available in Settings and is offered again on the next launch.
    pub fn set_app_update_aside(&self, version: String) -> Result<(), crate::data::DataError> {
        self.app_updates.set_aside(version)
    }

    /// A manual check bypasses the automatic schedule.
    pub async fn check_app_update(&self) -> Result<(), crate::app_updates::AppUpdateError> {
        self.app_updates.check(true).await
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

    /// The OS is about to suspend the process: no new keys are leased, and
    /// a sign-in under way stops (a password already sent waits out its
    /// pause, never resent at once).
    pub async fn suspend(&self) {
        self.sessions.suspend();
        self.runtime.suspend().await;
    }

    /// What sync is doing now. The same value is sent as `sync-snapshot`
    /// whenever it changes; shells read this on start and after a missed
    /// event.
    pub async fn sync_snapshot(&self) -> SyncSnapshot {
        self.sync.snapshot()
    }

    /// Records a cold background start before a mobile shell starts the driver.
    pub fn prepare_background_start(&self) {
        self.sync.prepare_background_start();
    }

    /// Starts the sync driver on the shell's runtime. A hint from inside a
    /// runtime starts it too.
    pub fn start(
        &self,
        handle: &tokio::runtime::Handle,
    ) -> Result<(), crate::runtime_tasks::RuntimeTaskError> {
        self.sync.start(handle)
    }

    /// Attaches the shell's school web view: the pages the person opens.
    pub fn attach_school_browser(
        &self,
        browser: Arc<dyn SchoolBrowser>,
    ) -> Result<Arc<SchoolBrowserEngine>, SchoolBrowserError> {
        let mut owner = self
            .school_browser
            .lock()
            .map_err(|_| SchoolBrowserError::Stopped)?;
        if owner.is_some() {
            return Err(SchoolBrowserError::InvalidInput(
                "School browser is already attached.".into(),
            ));
        }
        let events = self.events.clone();
        let events: SchoolWebEvents = Arc::new(move |event| {
            if let Some(events) = &events {
                let _ = events.emit(event.into());
            }
        });
        let engine = SchoolBrowserEngine::new(self.sessions.clone(), events, browser)?;
        let plan = self.sync.hints();
        engine.on_kyomu_left(Arc::new(move || plan.kyomu_web_left()));
        let (plan, store) = (self.sync.hints(), self.store.clone());
        engine.on_hand_in_left(Arc::new(move |activity| {
            match store.lms_course_of(activity) {
                Ok(Some(course)) => plan.hand_in_left(course),
                Ok(None) => {}
                Err(error) => crate::diagnostics::report("school_browser", &error),
            }
        }));
        *owner = Some(engine.clone());
        Ok(engine)
    }

    /// The shell's port into the web view's cookie store, where Core writes
    /// an account's identity before a web operation opens a school page, and
    /// clears the school websites on a sign-out.
    pub fn attach_web_cookies(&self, seed: Arc<dyn WebCookieSeed>) {
        self.sessions.attach_web(seed);
    }

    /// The school accounts' sessions.
    pub fn sessions(&self) -> &SchoolSessions {
        &self.sessions
    }

    /// Gives the school browser what this device applies to every site's
    /// pages (`DataService::school_page_customization`), which reloads the
    /// open ones a change reaches. Every shell calls it before it opens a
    /// school site: a view passes through other sites' pages.
    pub fn apply_school_page_styles(&self) {
        let Ok(browser) = self.school_browser() else {
            return;
        };
        for site in app_school::browser::presets::SITES {
            let applied = self
                .store
                .school_page_customization(site)
                .map_err(|error| error.to_string())
                .and_then(|styles| {
                    browser
                        .set_customization(site, styles)
                        .map_err(|error| error.to_string())
                });
            if let Err(error) = applied {
                log::warn!("[school-web] styles did not reach {site:?}: {error}");
            }
        }
    }

    /// The styles switch the page in front of `site` shows
    /// (`SchoolWebPage::styles`): turns this device's styles for the site the
    /// page belongs to on or off, the same setting as in Settings, and the
    /// page shows the change at once.
    pub fn set_school_page_styles(
        &self,
        site: crate::lifecycle::SchoolSite,
        on: bool,
    ) -> Result<crate::workspace::WorkspaceCommit, crate::data::DataError> {
        let site = self
            .school_browser()
            .map_or(site, |browser| browser.styled_site(site));
        let commit = self
            .workspace
            .commit(crate::workspace::WorkspaceIntent::SetPreferences {
                changes: vec![crate::schedule::Preference::SiteStylesOn { site, on }],
            })?;
        self.apply_school_page_styles();
        Ok(commit)
    }

    pub fn school_browser(&self) -> Result<Arc<SchoolBrowserEngine>, SchoolBrowserError> {
        self.school_browser
            .lock()
            .map_err(|_| SchoolBrowserError::Stopped)?
            .clone()
            .ok_or_else(|| SchoolBrowserError::Platform("School browser is unavailable.".into()))
    }

    /// The one way a shell connects a school account: sign in over HTTP
    /// with the entered credentials (blank fields keep what is saved),
    /// through any refusal on record and in place of a sign-in running. They
    /// are saved, and reach the synchronized Keychain item and cloud sync,
    /// only once the school accepts them; anything else is the Connect
    /// form's to show and changes nothing.
    pub async fn connect_school(
        &self,
        profile: SchoolAuthProfile,
        credentials: SchoolCredentials,
    ) -> Result<SchoolConnectOutcome, CredentialMutationError> {
        // Blank fields fill from what the vault holds now, under the
        // account's permit (`SchoolSessions::connect`).
        Ok(self.sessions.connect(profile, credentials).await?)
    }

    /// The person's Retry: one sign-in with the credentials saved now, read
    /// again first.
    pub async fn retry_school(&self, profile: SchoolAuthProfile) -> SchoolSessionSnapshot {
        self.sessions.retry(profile).await
    }

    /// Local, foreground read of the saved Science Tokyo account's current App OTP.
    pub fn school_otp_code(&self) -> Result<Option<SchoolOtpCode>, SchoolAuthError> {
        let Some(permit) = self.sessions.permit(SchoolAuthProfile::Science) else {
            return Ok(None);
        };
        let code = self.auth.current_otp()?;
        Ok(code.filter(|_| !permit.is_cancelled()))
    }

    /// Both accounts' sessions as shells render them.
    pub fn school_session(&self) -> SchoolSessionSnapshot {
        self.sessions.snapshot()
    }

    /// Forgets the account's credentials and signs it out of this device:
    /// once every operation of the account has ended, the credentials,
    /// Core's session, the LMS token and the school websites in the web
    /// view go (`SchoolSessions::sign_out`).
    pub async fn delete_credentials(
        &self,
        profile: SchoolAuthProfile,
    ) -> Result<bool, CredentialMutationError> {
        self.owner_gate.close();
        Ok(self.sessions.sign_out(profile).await?)
    }

    /// Runs one of the person's scheduled tasks now.
    pub async fn run_scheduled(
        &self,
        id: String,
    ) -> Result<Result<String, SchedulerError>, RuntimeError> {
        self.runtime.run_scheduled(&self.store, id).await
    }

    /// Evaluate a page's related queries against one coherent database snapshot.
    pub fn schedule_query(
        &self,
        queries: Vec<crate::schedule::WorkspaceQuery>,
    ) -> Result<ScheduleQuerySnapshot, ReadModelError> {
        if queries.len() > 64 {
            return Err(ReadModelError::InvalidInput(
                "Too many schedule queries.".into(),
            ));
        }
        // Read before the data, so it is never newer than what was read.
        let seq = self.store.commit_seq();
        let reads = crate::schedule::reads_of(&queries);
        // Only the tables the queries are computed from.
        let fields = crate::schedule::loaded_fields(&queries);
        let (workspace, school, _) = self.store.view(&fields)?;
        let values = queries
            .into_iter()
            .map(|query| crate::schedule::query(&workspace, &school, query))
            .collect::<Result<Vec<_>, _>>()?;
        let hashes = values.iter().map(content_hash).collect::<Result<_, _>>()?;
        let valid_until = values
            .iter()
            .filter_map(crate::schedule::WorkspaceQueryResult::changes_at)
            .min()
            .map(|at| at.to_utc().to_rfc3339());
        Ok(ScheduleQuerySnapshot {
            values,
            reads,
            seq,
            hashes,
            valid_until,
        })
    }

    pub fn finder_query(
        &self,
        request: crate::course_query::FinderRequest,
    ) -> Result<crate::course_query::FinderPage, ReadModelError> {
        let seq = self.store.commit_seq();
        // Only what a page reads besides the catalog; cached, so each
        // keystroke reads the same view.
        let fields =
            workspace_changes::loaded_fields(crate::course_query::FINDER_READS.iter().copied());
        let (workspace, _, content_revision) = self.store.view(&fields)?;
        let mut page = self
            .finder
            .page(&self.store, &workspace, &content_revision, request)?;
        page.seq = seq;
        Ok(page)
    }

    /// Builds the course finder for the quarter the planner opens on (the
    /// overview's `courses_term`): the year's catalog and the person's
    /// context, which the first search would otherwise wait for. A shell
    /// that shows the finder calls it once its first page has rendered; a
    /// search that comes in while it runs waits for this build, not its own.
    pub fn prepare_finder(&self) -> Result<(), ReadModelError> {
        let overview =
            self.schedule_query(vec![crate::schedule::WorkspaceQuery::WorkspaceOverview {
                term: String::new(),
            }])?;
        let Some(crate::schedule::WorkspaceQueryResult::WorkspaceOverview(overview)) =
            overview.values.into_iter().next()
        else {
            return Ok(());
        };
        let term = overview.courses_term;
        let year = u16::try_from(crate::schedule::Term::parse(&term)?.year).map_err(|_| {
            ReadModelError::InvalidInput("The planner's quarter has no year.".into())
        })?;
        self.finder_query(crate::course_query::FinderRequest {
            year,
            term,
            include_ineligible: false,
            keys: overview.default_finder_keys,
            input: String::new(),
            action: None,
            offset: 0,
            limit: 0,
        })?;
        Ok(())
    }

    pub async fn shutdown(&self) {
        #[cfg(feature = "agent")]
        self.agent_access.detach();
        self.reminders.shutdown().await;
        // Reads stop before the sessions they read with.
        self.sync.shutdown().await;
        if let Ok(browser) = self.school_browser() {
            browser.shutdown().await;
        }
        self.sessions.shutdown().await;
        self.runtime.shutdown().await;
        if let Some(events) = &self.events {
            events.clear();
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CredentialMutationError {
    #[error(transparent)]
    Auth(#[from] SchoolAuthError),
    #[error(transparent)]
    Browser(#[from] SchoolBrowserError),
}

/// The shell's ports for Core's deadline duties (`Core::attach_ports`).
#[derive(Default)]
pub struct PlatformPorts {
    pub exporter: Option<Arc<dyn ScheduledExporter>>,
    pub notifications: Option<Arc<dyn crate::schedule::NotificationSink>>,
    pub cloud: Option<crate::cloud_sync::CloudServices>,
}

#[derive(Debug, thiserror::Error)]
pub enum ReadModelError {
    #[error(transparent)]
    Data(#[from] crate::data::DataError),
    #[error(transparent)]
    Schedule(#[from] crate::schedule::ScheduleError),
    #[error(transparent)]
    Finder(#[from] crate::course_query::FinderError),
    #[error(transparent)]
    Catalog(#[from] crate::catalog::CatalogError),
    #[error("{0}")]
    InvalidInput(String),
}

#[derive(serde::Serialize)]
pub struct ScheduleQuerySnapshot {
    pub values: Vec<crate::schedule::WorkspaceQueryResult>,
    /// The changes the values were computed from (`WorkspaceQuery::reads`);
    /// a shell re-runs the queries when an event names one.
    pub reads: Vec<WorkspaceChange>,
    /// `DataStore::commit_seq` read before the values' data.
    pub seq: u64,
    /// A digest of each value's content, in order. An answer whose digest
    /// equals the one a shell shows changed nothing it renders: the shell
    /// keeps what it has (`cp7m4s`).
    pub hashes: Vec<String>,
    /// When the values change with time alone (`changes_at`), with no
    /// commit to announce it: a shell holding them reads again from then.
    pub valid_until: Option<String>,
}

/// The digest of `value`'s content (`ScheduleQuerySnapshot::hashes`).
fn content_hash(value: &impl serde::Serialize) -> Result<String, ReadModelError> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    serde_json::to_vec(value)
        .map_err(crate::data::DataError::from)?
        .hash(&mut hasher);
    Ok(format!("{:016x}", hasher.finish()))
}

#[cfg(test)]
#[path = "tests/facade.rs"]
mod tests;
