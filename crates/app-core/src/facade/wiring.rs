//! How Core's services are built and registered with the plan engine, in one
//! place: the order they start in and which holds which.
#[cfg(not(feature = "demo"))]
use super::ExamShareSlot;
use super::{
    relay::{CoreEvents, StoreChanges, StoreEvents},
    Core,
};
#[cfg(feature = "desktop-workspaces")]
use crate::assignments::workspaces::AssignmentWorkspaces;
#[cfg(feature = "agent")]
use crate::{agent_access::AgentAccess, assignments::submissions::SubmissionService};
use crate::{
    course_files::CourseFiles,
    events::{job_events, update_events, CoreEvent, EventSink},
    widgets,
    workspace::WorkspaceService,
};
#[cfg(feature = "agent")]
use app_infra::diagnostics;
use app_jobs::{
    cleanup::{Cleaner, Maintenance},
    cloud::Cloud,
    exports::Scheduled,
    public::{updates::UpdateChecks, AnnouncementBoundary},
    reminders::ReminderService,
    runtime::CoreRuntime,
    school::SchoolReaders,
    sync::PlanEngine,
};
use app_local::store::DataStore;
use app_rules::schedule::reminders::REMINDER_FIELDS;
use app_school::{
    moodle::MoodleClient,
    session::{auth::SchoolAuthService, Network, SchoolSessions},
};
use std::sync::{Arc, Mutex};

impl Core {
    pub(super) fn build(
        store: DataStore,
        auth: Arc<SchoolAuthService>,
        events: Option<Arc<dyn EventSink>>,
    ) -> Self {
        let sync = PlanEngine::new(store.clone(), auth.clone(), Network::Unknown);
        let plan_hints = sync.hints();
        let widgets = Arc::new(widgets::Publisher::new(store.clone(), plan_hints.clone()));
        sync.register(widgets.clone());
        let events =
            events.map(|events| Arc::new(CoreEvents::new(events, plan_hints.clone(), &widgets)));
        if let Some(events) = &events {
            sync.set_events(job_events(events.clone()));
        }
        let runtime = Arc::new(CoreRuntime::new(sync.hints()));
        let reminders = ReminderService::new(store.clone());
        let app_updates = Arc::new(UpdateChecks::new(
            store.clone(),
            events.as_ref().map(|events| update_events(events.clone())),
        ));
        sync.register(app_updates.clone());
        let announcements = Arc::new(AnnouncementBoundary::new(store.clone()));
        sync.register(announcements.clone());
        #[cfg(feature = "agent")]
        let agent_access = Arc::new(AgentAccess::new(store.clone()));
        #[cfg(feature = "agent")]
        let account_setup = Arc::new(crate::agent::setup::AccountSetup::new(
            events.clone().map(|events| events as Arc<dyn EventSink>),
        ));
        // The demo scene has no school network at all: every sign-in ends
        // offline before it sends anything.
        #[cfg(feature = "demo")]
        let school_http = None;
        #[cfg(not(feature = "demo"))]
        let school_http = app_school::hosts::Http::new().ok();
        let sessions = SchoolSessions::new(school_http, auth.clone());
        if let Some(events) = events.clone() {
            sessions.listen(Arc::new(move |snapshot| {
                let _ = events.emit(CoreEvent::SchoolSession(snapshot));
            }));
        }
        // Without sessions a course file not already on disk fails to load
        // instead of fetching.
        #[cfg(not(feature = "demo"))]
        runtime.downloads.attach_sessions(sessions.clone());
        let moodle = Arc::new(MoodleClient::new(
            auth.clone(),
            sessions.credential_signal(),
        ));
        sync.attach_school(SchoolReaders {
            sessions: sessions.clone(),
            moodle: moodle.clone(),
            kyomu_menu: Default::default(),
        });
        let sync = Arc::new(sync);
        store.observe(Arc::new(StoreChanges {
            events: events
                .clone()
                .map(|events| StoreEvents::new(events, &store)),
            runtime: Arc::downgrade(&runtime),
            reminders: reminders.changes(),
            reminder_reads: REMINDER_FIELDS.to_vec(),
            plan: plan_hints.clone(),
            widgets: Arc::downgrade(&widgets),
            app_updates: Arc::downgrade(&app_updates),
            announcements: Arc::downgrade(&announcements),
            #[cfg(feature = "agent")]
            agent_access: Arc::downgrade(&agent_access),
        }));
        let course_files = CourseFiles::new(store.clone(), runtime.downloads.clone());
        #[cfg(feature = "desktop-workspaces")]
        let assignment_workspaces = AssignmentWorkspaces::new(course_files.clone());
        let hand_in_uploads = Arc::new(app_school::moodle::HandInUploads::new(
            moodle.clone(),
            sessions.clone(),
        ));
        // A ledger that cannot open leaves writes off and reads untouched;
        // the tools answer with the reason.
        #[cfg(feature = "agent")]
        let (lms_submissions, write_grant) =
            app_school::moodle::LmsSubmissions::new(moodle, sessions.clone());
        #[cfg(feature = "agent")]
        let submissions = Arc::new(
            SubmissionService::open(
                &store,
                assignment_workspaces.clone(),
                Arc::new(lms_submissions),
                write_grant,
                plan_hints.clone(),
                runtime.tasks().clone(),
            )
            .map_err(|error| {
                diagnostics::report("submissions", &error);
                app_rules::error::CoreFailure::of(&error)
            }),
        );
        // Every deadline of Core, run by the one engine.
        sync.register(Arc::new(sessions.clone()));
        sync.register(Arc::new(reminders.clone()));
        sync.register(Arc::new(Scheduled {
            scheduler: runtime.scheduler(),
            store: store.clone(),
        }));
        sync.register(Arc::new(Cloud(runtime.cloud_slot())));
        #[cfg(not(feature = "demo"))]
        let exam_share = ExamShareSlot::default();
        let downloads = course_files.clone();
        let cleaners: Vec<Cleaner> = vec![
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
        sync.register(Arc::new(Maintenance::new(store.clone(), cleaners)));
        #[cfg(feature = "agent")]
        {
            sync.register(agent_access.clone());
            if let Ok(submissions) = submissions.as_ref() {
                sync.register(Arc::new(submissions.clone()));
            }
        }
        Self {
            #[cfg(feature = "agent")]
            submissions,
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
            #[cfg(feature = "agent")]
            account_setup,
            sessions,
            #[cfg(not(feature = "demo"))]
            exam_share,
            school_browser: Mutex::new(None),
            hand_in_uploads,
            owner_gate: Default::default(),
            store,
            auth,
            runtime,
            events,
            reset_lease: Default::default(),
            finder: Default::default(),
            widgets,
            app_updates,
            #[cfg(all(
                feature = "campus-printer",
                any(windows, target_os = "android", target_os = "ios")
            ))]
            campus_print_turn: Default::default(),
        }
    }
}
