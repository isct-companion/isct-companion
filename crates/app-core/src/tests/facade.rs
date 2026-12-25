use super::*;
use crate::{
    events::CoreEvent,
    events::EventError,
    test_support::MemoryVault,
    workspace::{tests::ReadBack, WorkspaceIntent},
};
use app_infra::clock;
use app_jobs::{
    cloud::{
        self, CloudFuture, CloudProvider, CloudSync, CloudSyncError, CloudTransport, CloudVersion,
    },
    exports::ScheduledExporter,
    reminders::NotificationSinkError,
    school::Hint,
};
use app_local::{
    backup::BackupError,
    ingest::lms,
    store::{self, sync_state, WorkspaceChangeSource},
};
use app_rules::{
    error,
    schedule::reminders::NotificationItem,
    views::query,
    workspace::changes::{self, WorkspaceChange},
};
use app_school::session::{
    auth::{SchoolAuthProfile, SchoolCredentials},
    Network,
};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

struct NoopEvents;
impl EventSink for NoopEvents {
    fn emit(&self, _event: crate::events::CoreEvent) -> Result<(), EventError> {
        Ok(())
    }
}

struct NoopExporter;
impl ScheduledExporter for NoopExporter {
    fn export(&self) -> Result<(), BackupError> {
        Ok(())
    }
}

struct NoopNotifications;
impl NotificationSink for NoopNotifications {
    fn deliver<'a>(
        &'a self,
        _item: NotificationItem,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<(), NotificationSinkError>> + Send + 'a>,
    > {
        Box::pin(async { Ok(()) })
    }
}

struct NoopCloud;
impl CloudTransport for NoopCloud {
    fn disconnect(&self, _provider: CloudProvider) -> Result<(), CloudSyncError> {
        Ok(())
    }
    fn read_workspace<'a>(
        &'a self,
        _provider: CloudProvider,
    ) -> CloudFuture<'a, Option<serde_json::Value>> {
        Box::pin(async { Ok(None) })
    }
    fn merge_and_push<'a>(
        &'a self,
        _provider: CloudProvider,
        document: &'a serde_json::Value,
        _device: &'a str,
        _kind: app_jobs::cloud::UploadKind,
    ) -> CloudFuture<'a, serde_json::Value> {
        Box::pin(async move { Ok(document.clone()) })
    }
    fn versions<'a>(&'a self, _provider: CloudProvider) -> CloudFuture<'a, Vec<CloudVersion>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn restore_documents<'a>(
        &'a self,
        _provider: CloudProvider,
        _revision: u64,
    ) -> CloudFuture<'a, (serde_json::Value, serde_json::Value)> {
        Box::pin(async {
            Err(CloudSyncError::Document(
                app_jobs::cloud::document::DocumentError::failed(
                    error::ErrorCode::Network,
                    "version missing",
                ),
            ))
        })
    }
}

/// A cloud that takes every request and answers none.
#[derive(Default)]
struct SilentCloud(tokio::sync::Notify);
impl SilentCloud {
    fn asked<T: Send + 'static>(&self) -> CloudFuture<'_, T> {
        self.0.notify_one();
        Box::pin(std::future::pending())
    }
}
impl CloudTransport for SilentCloud {
    fn disconnect(&self, _provider: CloudProvider) -> Result<(), CloudSyncError> {
        Ok(())
    }
    fn read_workspace<'a>(
        &'a self,
        _provider: CloudProvider,
    ) -> CloudFuture<'a, Option<serde_json::Value>> {
        self.asked()
    }
    fn merge_and_push<'a>(
        &'a self,
        _provider: CloudProvider,
        _document: &'a serde_json::Value,
        _device: &'a str,
        _kind: app_jobs::cloud::UploadKind,
    ) -> CloudFuture<'a, serde_json::Value> {
        self.asked()
    }
    fn versions<'a>(&'a self, _provider: CloudProvider) -> CloudFuture<'a, Vec<CloudVersion>> {
        self.asked()
    }
    fn restore_documents<'a>(
        &'a self,
        _provider: CloudProvider,
        _revision: u64,
    ) -> CloudFuture<'a, (serde_json::Value, serde_json::Value)> {
        self.asked()
    }
}

struct SignedIn;
impl cloud::CloudSignIn for SignedIn {
    fn signed_in(&self) -> Result<bool, CloudSyncError> {
        Ok(true)
    }
    fn sign_in(&self) -> CloudFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }
}

struct DropEvents(Arc<AtomicBool>);
impl EventSink for DropEvents {
    fn emit(&self, _event: crate::events::CoreEvent) -> Result<(), EventError> {
        Ok(())
    }
}
impl Drop for DropEvents {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

fn store(name: &str) -> DataStore {
    crate::test_support::data(&format!("app-core-{name}"))
}

/// No account is saved.
fn auth() -> Arc<SchoolAuthService> {
    Arc::new(SchoolAuthService::new(MemoryVault::default()))
}

/// Offline: the started planner holds every key instead of reading.
fn start_offline(core: &Core) {
    core.sync_hint(Hint::Network {
        network: Network::Offline,
    });
    core.start(&tokio::runtime::Handle::current()).unwrap();
}

/// A cloud sync over `store`, and the services a test attaches to it.
fn cloud(name: &str, store: DataStore) -> (CloudSync, cloud::CloudServices) {
    let root = crate::test_support::made_folder(&format!("app-core-{name}"));
    let cloud = CloudSync::new(
        root.join("cloud.sqlite"),
        &[CloudProvider::GoogleDrive],
        &[],
    )
    .unwrap();
    let services = cloud::CloudServices {
        backup: app_local::backup::BackupService::new(store),
        transport: Arc::new(NoopCloud),
        events: crate::events::cloud_events(Arc::new(NoopEvents)),
    };
    (cloud, services)
}

// Forgetting an account needs no school browser or web port: the saved
// credentials and Core's session go together.
#[tokio::test]
async fn forgetting_an_account_works_without_a_school_browser() {
    let store = store("auth");
    let auth = auth();
    let core = Core::new(store, auth.clone());
    let profile = SchoolAuthProfile::TokyoTech;
    auth.promote(
        profile,
        &SchoolCredentials {
            username: "student".into(),
            password: "secret".into(),
            otp_secret: String::new(),
            matrix: "A".repeat(70),
        },
    )
    .unwrap();
    assert!(auth.load(profile).unwrap().is_some());
    assert!(core.delete_credentials(profile).await.unwrap());
    assert!(auth.load(profile).unwrap().is_none());
    core.shutdown().await;
}

#[tokio::test]
async fn the_wake_directive_names_the_next_deadline_of_the_attached_duties() {
    let core = Core::new(store("directive"), auth());
    start_offline(&core);
    let mut directives = core.wake_directives();
    core.attach_ports(crate::facade::PlatformPorts {
        exporter: Some(Arc::new(NoopExporter)),
        notifications: Some(Arc::new(NoopNotifications)),
        cloud: None,
    });
    let directive = tokio::time::timeout(
        Duration::from_secs(5),
        directives.wait_for(|directive| {
            directive.at.is_some_and(|at| at > clock::now())
                && directive
                    .background
                    .iter()
                    .any(|request| request.work == app_jobs::engine::BackgroundWork::Local)
        }),
    )
    .await
    .unwrap()
    .unwrap()
    .clone();
    assert!(directive.at.unwrap() <= clock::now() + chrono::Duration::minutes(2));
    core.shutdown().await;
}

/// The plan is made from the settings and the followed data too, so a commit
/// to them is planned from at once: until then a dataset turned off kept its
/// old row, and a read that cellular had held went on waiting, until
/// something unrelated evaluated the plan.
#[tokio::test]
async fn a_followed_dataset_turned_off_leaves_the_plan_at_once() {
    use app_jobs::status::DataState;
    let core = Core::new(store("plan-settings"), auth());
    start_offline(&core);
    assert!(core.sync.wait_quiet(Duration::from_secs(5)).await);
    let calendar = || {
        let status = core.sync.snapshot().references;
        status
            .into_iter()
            .find(|dataset| dataset.kind == "calendar")
            .map(|dataset| dataset.status.state)
            .unwrap()
    };
    assert_ne!(calendar(), DataState::Off);
    core.workspace
        .commit(WorkspaceIntent::SetSubscription {
            subscription_kind: "calendar".into(),
            enabled: false,
        })
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while calendar() != DataState::Off {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the plan is made again");
    core.shutdown().await;
}

#[tokio::test]
async fn shutdown_releases_the_native_event_port() {
    let dropped = Arc::new(AtomicBool::new(false));
    let core = Core::with_events(
        store("event-release"),
        auth(),
        Arc::new(DropEvents(dropped.clone())),
    );
    start_offline(&core);
    assert!(!dropped.load(Ordering::Acquire));
    core.shutdown().await;
    assert!(dropped.load(Ordering::Acquire));
}

#[derive(Default)]
struct RecordedEvents(Mutex<Vec<(&'static str, serde_json::Value)>>);
impl EventSink for RecordedEvents {
    fn emit(&self, event: crate::events::CoreEvent) -> Result<(), EventError> {
        self.0
            .lock()
            .map_err(|_| EventError::Delivery("recorder unavailable".into()))?
            .push((event.name(), event.payload()));
        Ok(())
    }
}

/// Every launch checks at once and again 12 hours after an answer. A version
/// the person set aside is not offered again by later checks in the same run,
/// and a check they start while one is reading shares its single answer. A
/// listing that is missing or unreachable is never "up to date": the last
/// answer stands, the person hears the check failed, and it is retried.
#[cfg(all(
    debug_assertions,
    not(any(feature = "demo", target_os = "ios", target_os = "android"))
))]
#[tokio::test]
async fn update_checks_offer_a_version_once_per_run() {
    use app_jobs::{engine::Duty, public::updates::UpdateChecks};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let events = Arc::new(RecordedEvents::default());
    let store = store("shared-update");
    let checks = Arc::new(UpdateChecks::new(
        store.clone(),
        Some(crate::events::update_events(events.clone())),
    ));
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    checks.use_fixture(format!(
        "http://{}/latest.json",
        server.local_addr().unwrap()
    ));
    // Nothing runs before a shell says which version it is.
    assert_eq!(checks.next_due(), None);
    checks.start("1.0.0".into());
    assert_eq!(checks.next_due(), Some(chrono::DateTime::UNIX_EPOCH));

    let workspace = crate::workspace::WorkspaceService::new(store.clone());
    let enable = |on| {
        workspace
            .commit(WorkspaceIntent::SetPreferences {
                changes: vec![app_rules::views::preferences::Preference::AppUpdateChecks { on }],
            })
            .unwrap();
    };
    enable(false);
    tokio::time::timeout(Duration::from_secs(2), checks.clone().run())
        .await
        .unwrap();
    assert_eq!(checks.next_due(), None);
    enable(true);
    checks.settings_changed();
    assert_eq!(checks.next_due(), Some(chrono::DateTime::UNIX_EPOCH));

    // The listing as the release publishes it, one answer per request.
    let serve = |answer: &'static str| {
        let server = &server;
        async move {
            let (mut socket, _) = server.accept().await.unwrap();
            let mut request = [0; 2048];
            assert!(socket.read(&mut request).await.unwrap() > 0);
            socket.write_all(answer.as_bytes()).await.unwrap();
        }
    };
    const NEWER: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 19\r\nConnection: close\r\n\r\n{\"version\":\"1.1.0\"}";
    const CURRENT: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 19\r\nConnection: close\r\n\r\n{\"version\":\"1.0.0\"}";
    // Android's listing appears only once the signed APK is attached.
    const NONE: &str = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let published = || events.0.lock().unwrap().len();

    let before = clock::now();
    let (found, ()) = tokio::join!(checks.check(false), serve(NEWER));
    found.unwrap();
    let offered = checks.current().unwrap();
    assert_eq!(offered.release.as_ref().unwrap().version, "1.1.0");
    assert!(offered.prompt);
    assert!(checks.next_due().unwrap() >= before + chrono::Duration::hours(12));

    // "Later" withdraws the prompt at once, and the next check keeps it withdrawn.
    checks.set_aside("1.1.0".into()).unwrap();
    let (again, ()) = tokio::join!(checks.check(false), serve(NEWER));
    again.unwrap();
    let aside = checks.current().unwrap();
    assert_eq!(aside.release, offered.release);
    assert!(!aside.prompt);
    assert_eq!(
        *events.0.lock().unwrap(),
        vec![
            ("app-update", json!(offered)),
            ("app-update", json!(aside)),
            ("app-update", json!(aside)),
        ]
    );

    // A missing listing keeps the release found before, tells the person
    // their check failed, and is retried after the backoff, not in 12 hours.
    let before = clock::now();
    let (missing, ()) = tokio::join!(checks.check(true), serve(NONE));
    assert!(missing.is_err());
    let failed = checks.current().unwrap();
    assert_eq!(failed.release, offered.release);
    assert!(failed.check_failed && !failed.up_to_date);
    assert!(checks.next_due().unwrap() <= clock::now() + chrono::Duration::minutes(5));
    assert!(checks.next_due().unwrap() >= before + chrono::Duration::minutes(5));
    assert_eq!(published(), 4);

    // The person's check joins the automatic one: one read, one answer.
    let (automatic, manual, ()) =
        tokio::join!(biased; checks.check(false), checks.check(true), serve(CURRENT));
    automatic.unwrap();
    manual.unwrap();
    let current = checks.current().unwrap();
    assert!(current.up_to_date && !current.check_failed);
    assert_eq!(published(), 5);

    // A failed automatic read is retried after the shared backoff's first
    // step, and the answer before it stands without a new event.
    drop(server);
    let before = clock::now();
    assert!(checks.check(false).await.is_err());
    assert!(checks.current().unwrap().up_to_date);
    assert_eq!(published(), 5);
    let retry = checks.next_due().unwrap();
    assert!(
        (before + chrono::Duration::minutes(5)..=clock::now() + chrono::Duration::minutes(5))
            .contains(&retry)
    );
}

type Published = (WorkspaceChangeSource, Vec<WorkspaceChange>);

#[derive(Default)]
struct WorkspaceEvents {
    changes: Mutex<Vec<Published>>,
    /// The `seq` of each published event, in order.
    seqs: Mutex<Vec<u64>>,
    fail: AtomicBool,
}

impl WorkspaceEvents {
    fn published(&self) -> Vec<Published> {
        self.changes.lock().unwrap().clone()
    }

    /// Waits for a held background change; the window is 250 ms.
    fn wait_for(&self, count: usize) -> Vec<Published> {
        for _ in 0..200 {
            if self.published().len() >= count {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.published()
    }
}

impl EventSink for WorkspaceEvents {
    fn emit(&self, event: CoreEvent) -> Result<(), EventError> {
        if let CoreEvent::WorkspaceChanged {
            source,
            changes,
            seq,
        } = event
        {
            self.seqs.lock().unwrap().push(seq);
            self.changes.lock().unwrap().push((source, changes));
        }
        if self.fail.load(Ordering::Relaxed) {
            return Err(EventError::Delivery("event channel closed".into()));
        }
        Ok(())
    }
}

#[tokio::test]
async fn the_relay_folds_school_sessions_into_the_sync_snapshot() {
    use app_local::store::sync_state::Commit;
    use app_rules::freshness::{Key, Outcome};
    use app_school::session::{
        SchoolMaintenance, SchoolProfileSession, SchoolSessionProfiles, SchoolSessionSnapshot,
        SchoolSessionState,
    };
    let store = store("sync-sources");
    store
        .write(None, |transaction| {
            sync_state::commit(
                transaction,
                &Key::lms_deadlines(),
                Commit {
                    validator: None,
                    outcome: Outcome::Complete,
                    message: None,
                },
                "2026-10-19T02:46:13Z".parse().unwrap(),
            )
        })
        .unwrap();
    let recorded = Arc::new(RecordedEvents::default());
    let auth = auth();
    auth.promote(
        SchoolAuthProfile::Science,
        &SchoolCredentials {
            username: "student".into(),
            password: "secret".into(),
            otp_secret: "JBSWY3DPEHPK3PXP".into(),
            matrix: String::new(),
        },
    )
    .unwrap();
    let core = Core::with_events(store, auth, recorded.clone());
    start_offline(&core);
    let relay = core.events.clone().unwrap();
    let session = |state, maintenance| SchoolProfileSession {
        sign_out_pending: false,
        refusal_unsaved: false,
        presentation: app_school::session::SignInPresentation::for_profile(
            state, None, None, false,
        ),
        state,
        problem: None,
        maintenance,
    };
    let revision = 42;
    relay
        .emit(CoreEvent::SchoolSession(SchoolSessionSnapshot {
            revision,
            profiles: SchoolSessionProfiles {
                science: session(SchoolSessionState::Normal, None),
                tokyo_tech: session(
                    SchoolSessionState::Normal,
                    Some(SchoolMaintenance {
                        notice: Some("閉局中".into()),
                    }),
                ),
            },
        }))
        .unwrap();
    // The relay passes every event on; the snapshot follows as its own event,
    // and the query answers what the last one said, for a shell that missed it.
    let sent = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let current = serde_json::to_value(core.sync_snapshot().await).unwrap();
            let last = recorded
                .0
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|(name, _)| *name == "sync-snapshot")
                .map(|(_, payload)| payload.clone());
            if last.as_ref() == Some(&current)
                && current["sources"][1]["maintenance"].is_string()
                && current["sources"][0]["lastUpdated"].is_string()
            {
                return current;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let session = recorded
        .0
        .lock()
        .unwrap()
        .iter()
        .find_map(|(name, payload)| {
            (*name == "school-session" && payload["revision"] == revision).then(|| payload.clone())
        })
        .unwrap();
    assert_eq!(session["profiles"]["science"]["state"], "normal");
    assert_eq!(
        session["profiles"]["tokyoTech"]["maintenance"],
        json!({"notice": "閉局中"})
    );
    assert_eq!(sent["sources"][0]["source"], "lms");
    assert_eq!(sent["sources"][0]["session"], "normal");
    assert_eq!(sent["sources"][0]["lastUpdated"], "2026-10-19T02:46:13Z");
    assert_eq!(sent["sources"][1]["maintenance"], "閉局中");
    // Offline holds the signed-in profile's due keys without failing them.
    assert_eq!(sent["sources"][0]["held"], json!({"kind": "offline"}));
    assert!(sent["sources"][0]["failure"].is_null());
    core.shutdown().await;
}

fn admission_year(core: &Core, year: i32) -> Result<ReadBack, store::DataError> {
    core.workspace.apply(WorkspaceIntent::SetStudyProfile {
        admission_year: Some(year),
        study_enrollments: Vec::new(),
    })
}

/// Shells and agent adapters must not have to publish what they wrote: the
/// store's commit path reports every change, once, with its source.
#[test]
fn core_publishes_each_committed_write_once_whoever_made_it() {
    let store = store("published-writes");
    store
        .put_workspace_setting("devicePreferences", json!({"agentAccess":{"enabled":true}}))
        .unwrap();
    let events = Arc::new(WorkspaceEvents::default());
    let core = Core::with_events(store, auth(), events.clone());
    let changes = || events.published();
    let query_seq = || {
        core.schedule_query(vec![query::WorkspaceQuery::TeachingPeriods])
            .unwrap()
            .seq
    };
    let before = query_seq();

    admission_year(&core, 2026).unwrap();
    let [(source, names)] = &changes()[..] else {
        panic!("one event per committed intent: {:?}", changes());
    };
    assert_eq!(*source, WorkspaceChangeSource::UserIntent);
    assert!(names.contains(&WorkspaceChange::Settings), "{names:?}");
    // The event names the commit's sequence: an answer read before it is
    // older, one read after it is not.
    let heard = events.seqs.lock().unwrap()[0];
    assert!(before < heard, "{before} < {heard}");
    assert_eq!(query_seq(), heard);

    // A rejected intent and one that changes no row publish nothing and
    // leave the sequence where it was.
    assert!(matches!(
        admission_year(&core, 1999),
        Err(store::DataError::InvalidInput(_))
    ));
    admission_year(&core, 2026).unwrap();
    assert_eq!(changes().len(), 1);
    assert_eq!(query_seq(), heard);

    // An MCP tool writes outside WorkspaceService and is still published,
    // at once: it is the first background change.
    #[cfg(feature = "agent")]
    {
        core.agent()
            .call(
                "weekly_event_create",
                json!({"term":"2026-3Q","title":"Review","days":[1],"startTime":"09:00","endTime":"09:45"}),
            )
            .unwrap();
        let (source, names) = changes().last().cloned().unwrap();
        assert_eq!(source, WorkspaceChangeSource::Mcp);
        // A weekly event is a row of `personal_events`.
        assert!(names.contains(&WorkspaceChange::Events), "{names:?}");
    }

    // A failed delivery neither fails nor undoes the committed write.
    events.fail.store(true, Ordering::Relaxed);
    let after = admission_year(&core, 2027).unwrap();
    assert_eq!(after.workspace["academicProfile"]["admissionYear"], 2027);
    // The MCP write above exists only with the desktop's `agent` feature.
    assert_eq!(changes().len(), if cfg!(feature = "agent") { 3 } else { 2 });
}

/// The finder keeps its prepared catalog and personal context between
/// keystrokes. A catalog commit, an emptied cache.db and a workspace change
/// each show at the next query, never the cached state. A catalog commit
/// tells shells which year changed, at most once per window and year, with
/// the version a page read after it names; queries that miss together agree.
#[test]
fn finder_queries_follow_catalog_and_workspace_commits() {
    let store = store("finder-cache");
    let events = Arc::new(RecordedEvents::default());
    let core = Core::with_events(store.clone(), auth(), events.clone());
    let offering = |id: &str, year: u16, code: &str| {
        json!({"id":id,"year":year,"quarters":["3Q"],"code":code,
            "title":{"ja":code},"instructors":[],"instructionLanguage":"ja",
            "format":{"kinds":["lecture"]},"media":{},
            "credits":{"lecture":2,"exercise":0,"lab":0},"schedule":[],
            "academicUnit":{},"intensive":false,
            "syllabusUrl":app_rules::school::syllabus::syllabus_url(id, "ja"),"fetchedAt":{}})
    };
    // As the sync engine commits one department of a year.
    let land = |year: u16, rows: &[serde_json::Value]| {
        store
            .catalog_write(year, |transaction| {
                DataStore::catalog_upsert_offerings_in(transaction, rows)
            })
            .unwrap()
    };
    let query = || {
        core.finder_query(serde_json::from_value(json!({"year":2026,"term":"2026-3Q"})).unwrap())
            .unwrap()
    };
    let ids = |page: &app_rules::finder::FinderPage| {
        page.rows
            .iter()
            .map(|row| row.course["id"].as_str().unwrap_or_default().to_string())
            .collect::<Vec<_>>()
    };
    let catalog_events = |count: usize| {
        let heard = || {
            events
                .0
                .lock()
                .unwrap()
                .iter()
                .filter(|(name, _)| *name == "catalog-changed")
                .map(|(_, payload)| payload.clone())
                .collect::<Vec<_>>()
        };
        // A held change is delivered when its 250 ms window ends.
        for _ in 0..200 {
            if heard().len() >= count {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        heard()
    };

    // The window opens with the first change, after this instant.
    let window = std::time::Instant::now();
    land(2026, &[offering("202600001", 2026, "CSC.T101")]);
    let first = query();
    assert_eq!(ids(&first), ["202600001"]);
    // The first change goes out at once and names the version just read.
    assert_eq!(
        catalog_events(1),
        [json!({"year":2026,"version":first.catalog_version})]
    );
    // The rest of the window arrives merged, one event per year.
    land(2026, &[offering("202600002", 2026, "CSC.T201")]);
    land(2025, &[offering("202500001", 2025, "CSC.T101")]);
    let held = catalog_events(0).len();
    // A slow runner can spend the whole window on the writes, and the merged
    // change is then rightly out; only a window still open must hold it.
    if window.elapsed() < app_local::store::workspace_changes::COALESCE_WINDOW {
        assert_eq!(held, 1, "held until the window ends");
    }
    let page = query();
    assert_eq!(ids(&page), ["202600001", "202600002"]);
    assert_eq!(page.ineligible, 0);
    // The page names the data it was read from, so a shell can tell it is newer.
    assert!(page.catalog_version > first.catalog_version);
    let heard = catalog_events(3);
    assert_eq!(heard[1]["year"], 2026);
    assert!(heard[1]["version"].as_u64() > Some(first.catalog_version));
    assert_eq!(
        heard[2],
        json!({"year":2025,"version":page.catalog_version})
    );
    // A commit that changed no row of the catalog says nothing, even once
    // the window has passed.
    std::thread::sleep(Duration::from_millis(300));
    land(2026, &[offering("202600002", 2026, "CSC.T201")]);
    assert_eq!(catalog_events(0).len(), 3);

    // Cold queries made at once, as typing can now send them, agree.
    land(2026, &[offering("202600003", 2026, "CSC.T102")]);
    let pages: Vec<_> = std::thread::scope(|scope| {
        let running: Vec<_> = (0..4).map(|_| scope.spawn(query)).collect();
        running
            .into_iter()
            .map(|query| query.join().unwrap())
            .collect()
    });
    for concurrent in &pages {
        assert_eq!(ids(concurrent), ["202600001", "202600003", "202600002"]);
        assert_eq!(concurrent.catalog_version, pages[0].catalog_version);
    }

    store
        .put_workspace_setting(
            "academicProfile",
            json!({"name":"Mine","gradePath":[],"years":[],
                "studyEnrollments":[{"stage":"undergraduate","entryKind":"regular",
                "entryGrade":1,"admittedTerm":"2026-1Q"}]}),
        )
        .unwrap();
    let before = page.content_revision;
    let page = query();
    assert_eq!(page.ineligible, 1);
    assert_ne!(page.content_revision, before);

    store.rebuild_cache().unwrap();
    assert_eq!(query().stored, 0);
}

/// A sync commits key after key. The shell hears the first commit at once
/// and the rest of its window merged, each event naming what changed; those
/// names feed every field the commits changed.
#[test]
fn background_commits_reach_shells_merged_with_the_records_they_changed() {
    use app_local::store::sync_state::Commit;
    use app_rules::freshness::{Key, Outcome};
    use WorkspaceChangeSource::SchoolPull;
    let store = store("background-writes");
    let events = Arc::new(WorkspaceEvents::default());
    // Held so the store's commits reach `events`.
    let _core = Core::with_events(store.clone(), auth(), events.clone());
    // Every workspace field with the sync records, as one view reads them.
    let whole = || {
        let mut whole = serde_json::Value::clone(&store.load_reads().unwrap().0);
        let sync = store
            .view(&["freshness", "pageAvailability"].into_iter().collect())
            .unwrap()
            .0;
        for field in ["freshness", "pageAvailability"] {
            whole[field] = sync[field].clone();
        }
        whole
    };
    let before = whole();
    let renew = |transaction: &rusqlite::Transaction<'_>, at: &str| {
        sync_state::commit(
            transaction,
            &Key::lms_deadlines(),
            Commit {
                validator: None,
                outcome: Outcome::Complete,
                message: None,
            },
            at.parse().unwrap(),
        )
    };

    // An unchanged revalidation renews only its key's freshness.
    store
        .write(Some(SchoolPull), |transaction| {
            renew(transaction, "2026-10-19T02:46:13Z")
        })
        .unwrap();
    assert_eq!(
        events.published(),
        [(SchoolPull, vec![WorkspaceChange::Freshness])]
    );

    // The next key lands inside the window: held, then merged.
    store
        .write(Some(SchoolPull), |transaction| {
            transaction
                .execute(
                    "INSERT INTO registrations
                       (id, value, hash, updated_at, updated_by, rev, source)
                     VALUES ('kyomu:CSC.T251', ?1, 'h', '2026-10-19T02:47:00Z', 'school', 1, ?2)",
                    rusqlite::params![
                        json!({"id":"kyomu:CSC.T251","offeringId":"","code":"CSC.T251","title":"Test"})
                            .to_string(),
                        json!({"provider":"kyomu"}).to_string(),
                    ],
                )
                .map_err(store::DataError::from)?;
            renew(transaction, "2026-10-19T02:47:00Z")
        })
        .unwrap();
    assert_eq!(events.published().len(), 1, "held until the window ends");
    assert_eq!(
        events.wait_for(2)[1],
        (
            SchoolPull,
            vec![WorkspaceChange::Registrations, WorkspaceChange::Freshness]
        )
    );

    // Every field the commits changed is fed by a change they named, so a
    // shell that re-queries what reads those names misses none of it.
    let after = whole();
    let heard: Vec<WorkspaceChange> = events
        .published()
        .into_iter()
        .flat_map(|(_, names)| names)
        .collect();
    for (field, value) in after.as_object().unwrap() {
        if before.get(field) != Some(value) {
            assert!(
                changes::feeding(std::slice::from_ref(field))
                    .iter()
                    .any(|change| heard.contains(change)),
                "{field} changed, but no heard change feeds it"
            );
        }
    }
    assert_eq!(after["registrations"][0]["code"], "CSC.T251");
    assert!(after["freshness"]
        .as_object()
        .unwrap()
        .contains_key("lms.deadlines/all"));
}

/// Cloud capture follows local changes without a shell asking for it: a
/// committed write makes the cloud duty due a few seconds on, and once it
/// captured, nothing is due until the next change.
#[tokio::test]
async fn local_changes_bring_the_next_cloud_capture_forward() {
    let store = store("capture");
    let core = Core::new(store.clone(), auth());
    let (cloud, services) = cloud("capture", store);
    core.runtime.attach_cloud(cloud.clone()).unwrap();
    assert_eq!(cloud.next_due(), None, "no ports, nothing due");
    cloud.attach(services);
    assert!(cloud.next_due().is_some_and(|at| at <= clock::now()));
    cloud.run_due().await.unwrap();
    assert_eq!(cloud.next_due(), None, "captured; idle until a change");

    admission_year(&core, 2026).unwrap();
    let due = cloud.next_due().unwrap();
    assert!(due > clock::now() && due <= clock::now() + chrono::Duration::seconds(5));

    core.shutdown().await;
}

/// Turning a cloud on uploads at once. Nothing else wakes an idle engine, so
/// the queued first upload would wait for the next local change.
#[tokio::test]
async fn a_cloud_turned_on_uploads_without_waiting_for_another_event() {
    let store = store("turn-on");
    let core = Core::new(store.clone(), auth());
    let (cloud, services) = cloud("turn-on", store);
    core.runtime.attach_cloud(cloud.clone()).unwrap();
    cloud.attach(services.clone());
    // Offline: no school or reference read wakes the engine. The cloud duty
    // tries regardless.
    start_offline(&core);
    // The launch capture ran and the engine went idle.
    let mut directives = core.wake_directives();
    while tokio::time::timeout(Duration::from_millis(500), directives.changed())
        .await
        .is_ok()
    {}
    assert_eq!(cloud.next_due(), None);

    cloud
        .set_enabled(services, CloudProvider::GoogleDrive, true, &SignedIn)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while cloud.state().unwrap().providers[0].last_synced_at.is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the first upload ran");

    core.shutdown().await;
}

/// The driver runs the cloud pass, and only cloud sync's own shutdown ends a
/// request under way: waiting for the driver first held quitting up for as
/// long as the cloud did not answer.
#[tokio::test]
async fn a_cloud_that_does_not_answer_does_not_hold_shutdown_up() {
    let store = store("silent-cloud");
    let core = Core::new(store.clone(), auth());
    let (cloud, mut services) = cloud("silent-cloud", store);
    let silent = Arc::new(SilentCloud::default());
    services.transport = silent.clone();
    core.runtime.attach_cloud(cloud.clone()).unwrap();
    cloud.attach(services.clone());
    start_offline(&core);
    cloud
        .set_enabled(services, CloudProvider::GoogleDrive, true, &SignedIn)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), silent.0.notified())
        .await
        .expect("the pass asks the cloud");

    tokio::time::timeout(Duration::from_secs(5), core.shutdown())
        .await
        .expect("shutdown ends the request");
}

/// The id of LMS course 42 in a `seeded_store`.
fn lms_course(store: &DataStore) -> serde_json::Value {
    store.load_workspace().unwrap()["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|course| course["lmsCourseId"] == 42)
        .unwrap()["id"]
        .clone()
}

/// A store filled the way the app fills one: an LMS read with its outline
/// and deadlines, a catalog download, the quarter's calendar, and the
/// person's plans, events, exceptions, a placed course and a session mark.
fn seeded_store(name: &str) -> DataStore {
    use app_rules::school::lms::LmsDeadlines;
    use app_school::test_support::{validate_course, validate_deadlines, validate_enrolment};
    let store = store(name);
    let enrolment = validate_enrolment(json!({
        "language":"en",
        "courses":[
            {"id":42,"fullname":"演習 / Exercise","shortname":"SYN.T001[2026]","idnumber":"202602440",
             "coursecategory":"3","viewurl":"https://lms.s.isct.ac.jp/2025/course/view.php?id=42","hidden":false},
            {"id":43,"fullname":"講義 / Lecture","shortname":"SYN.T002[2026]","idnumber":"",
             "coursecategory":"3","viewurl":"https://lms.s.isct.ac.jp/2025/course/view.php?id=43","hidden":false}
        ],
        "timetables":[{"year":2026,"quarter":"3","slots":[
            {"courseId":42,"day":1,"period":1},{"courseId":42,"day":1,"period":2},
            {"courseId":43,"day":3,"period":5},{"courseId":43,"day":3,"period":6}],"unscheduled":[]}]
    }))
    .unwrap();
    let outline = validate_course(
        42,
        json!({"section":[{"id":"7","title":"Week 1","number":1}],"cm":[
            {"id":"1001","sectionid":"7","module":"assign","name":"Report","visible":true,"uservisible":true,
             "url":"https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=1001"},
            {"id":"1002","sectionid":"7","module":"resource","name":"Handout","visible":true,"uservisible":true,
             "url":"https://lms.s.isct.ac.jp/2025/mod/resource/view.php?id=1002"}]}),
    )
    .unwrap();
    let deadlines = validate_deadlines(LmsDeadlines {
        action_events: vec![json!({"instance":1001,"modulename":"assign","course":{"id":42},
            "timesort":1791900000,"url":"https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=1001"})],
        dated_events: vec![json!({"instance":1001,"modulename":"assign","course":{"id":42},
            "eventtype":"due","timesort":1791900000})],
    })
    .unwrap();
    store
        .write(Some(WorkspaceChangeSource::SchoolPull), |tx| {
            let now = clock::now();
            lms::apply_lms_enrolment(tx, &enrolment, now)?;
            lms::apply_lms_course(tx, &outline, now)?;
            lms::apply_lms_deadlines(tx, &deadlines, now)?;
            for (id, date, kind) in [
                ("calendar:2026:quarter-start:3Q", "2026-09-28", "quarter-start"),
                ("calendar:2026:quarter-end:3Q", "2026-12-02", "quarter-end"),
            ] {
                let value = json!({"id":id,"academicYear":2026,"quarter":"3Q","date":date,"type":kind,
                    "label":{"en":kind},"rev":1,"updatedAt":"2026-09-01T00:00:00Z","updatedBy":"reference"});
                tx.execute(
                    "INSERT INTO academic_calendar(id,value,hash,updated_at,updated_by,rev)
                     VALUES (?1,?2,'seed','2026-09-01T00:00:00Z','reference',1)",
                    rusqlite::params![id, value.to_string()],
                )
                .map_err(store::DataError::from)?;
            }
            Ok::<_, lms::IngestError>(())
        })
        .unwrap();
    store
        .catalog_upsert_offerings(&[json!({
            "id":"202602440", "year":2026, "quarters":["3Q"], "code":"SYN.T001",
            "title":{"en":"Exercise","ja":"演習"}, "instructors":[],
            "credits":{"lecture":1,"exercise":1,"lab":0}, "instructionLanguage":"ja",
            "format":{"kinds":["exercise"]}, "media":{}, "academicUnit":{}, "intensive":false,
            "fetchedAt":{}, "schedule":[{"kind":"weekly","day":1,"periods":[1,2],"room":{"en":"W1"}}],
            "syllabusUrl":"https://syllabus.s.isct.ac.jp/courses/202602440"
        })])
        .unwrap();
    let course = lms_course(&store);
    for (table, value) in [
        (
            "personal_events",
            json!({"kind":"event","termId":"2026-3Q","title":"Gym","room":"",
            "days":[2],"startTime":"07:00","endTime":"08:00"}),
        ),
        (
            "personal_events",
            json!({"kind":"event","termId":"2026-3Q","title":"Club","room":"",
            "days":[3],"startTime":"18:00","endTime":"19:00"}),
        ),
        (
            "calendar_exceptions",
            json!({"date":"2026-10-14","type":"no-class","label":"Trip"}),
        ),
        (
            "schedule_overrides",
            json!({"targetKey":format!("{}-weekly-0-2026-10-05", course.as_str().unwrap()),
            "targetKind":"course","courseId":course,"hidden":false,"mark":"cancelled"}),
        ),
        // A course only planned for the quarter: no membership puts it on
        // the timetable, only its plan item does.
        (
            "manual_courses",
            json!({"id":"planned-seminar","kind":"course","termId":"2026-3Q",
            "code":"","title":"Planned seminar","instructor":"","credits":1,
            "creditSplit":{"lecture":1,"exercise":0,"lab":0},"instructionLanguage":"other",
            "color":"#526e91","source":{"provider":"manual"},"meetings":[{"days":[2],
            "periods":[],"startTime":"13:30","endTime":"15:10","room":"S1"}]}),
        ),
        (
            "plan_items",
            json!({"kind":"plan-item","termId":"2026-3Q","courseId":"planned-seminar",
            "state":"planned"}),
        ),
    ] {
        store.put_user_record(table, value).unwrap();
    }
    store
}

/// Queries read only the tables their reads name (`DataStore::view`); each
/// answer must be the one the whole workspace gives.
#[test]
fn every_query_answers_from_its_view_as_from_the_whole_workspace() {
    let store = seeded_store("views");
    let course = lms_course(&store);
    // A second quarter exists only through the person's plan. Standalone
    // queries must see its coursework just as a full workspace does.
    store
        .put_user_record(
            "plan_items",
            json!({"kind":"plan-item","termId":"2026-4Q","courseId":course,"state":"planned"}),
        )
        .unwrap();
    let core = Core::new(store.clone(), auth());
    let snapshot = core.workspace.read_back().unwrap();
    assert!(snapshot.workspace["materials"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty()));
    let now = "2026-10-05T09:00:00+09:00";
    let queries = [
        json!({"kind":"teachingPeriods"}),
        json!({"kind":"workspaceOverview","term":"2026-3Q"}),
        json!({"kind":"subscriptionViews"}),
        json!({"kind":"planningWeek","term":"2026-3Q"}),
        json!({"kind":"academicYears","date":"2026-10-05","selectedYear":2026}),
        json!({"kind":"taskView","now":now}),
        json!({"kind":"today","now":now}),
        json!({"kind":"today","now":"2026-10-14T12:00:00+09:00"}),
        json!({"kind":"assignmentBoard","now":now}),
        json!({"kind":"courseDetail","courseId":course,"now":now}),
        json!({"kind":"courseContent","courseId":course,"now":now}),
        json!({"kind":"assignmentDetail","assignmentId":"lms-assignment:1001"}),
        json!({"kind":"lectureSearch","term":"2026-3Q","query":"handout"}),
        json!({"kind":"timetableWeeks","monday":"2026-10-05","reach":1}),
        json!({"kind":"todayAgenda","date":null,"now":now}),
        json!({"kind":"scheduledCourses","term":"2026-3Q"}),
        json!({"kind":"academicYear","year":2026}),
        json!({"kind":"timetableYear","year":2026}),
        json!({"kind":"quarterIcs","term":"2026-3Q","generatedAt":now}),
        json!({"kind":"intensiveDays","from":"2026-10-01","to":"2026-10-31","periods":[1,2]}),
        json!({"kind":"classGroups","today":"2026-10-05"}),
        // A `Records` answer loads only the fields it names: the settings
        // alone, one list, or the desktop shell's records together.
        json!({"kind":"records","fields":[]}),
        json!({"kind":"records","fields":["scheduledTasks"]}),
        json!({"kind":"records","fields":["assignments","materials","planItems"]}),
        json!({"kind":"records","fields":["academicProfile","assignments","courses","events",
            "gpaSummary","importStatus","intensiveSchedules","lmsCourses","memberships","syncStatus"]}),
    ];
    for raw in queries {
        let request: query::WorkspaceQuery = serde_json::from_value(raw).unwrap();
        let whole = serde_json::to_value(
            crate::read_models::schedule::query(
                &snapshot.workspace,
                &snapshot.school,
                request.clone(),
            )
            .unwrap(),
        )
        .unwrap();
        let viewed = core.schedule_query(vec![request.clone()]).unwrap();
        assert_eq!(
            serde_json::to_value(&viewed.values[0]).unwrap(),
            whole,
            "{request:?}"
        );
    }
    // Widgets read their view through their own `READS`; a view of what
    // every change feeds, freshness records included, must publish the same.
    let at = chrono::DateTime::parse_from_rfc3339(now)
        .unwrap()
        .with_timezone(&chrono::Utc);
    let (workspace, school, _) = store
        .view(&changes::loaded_fields(WorkspaceChange::ALL))
        .unwrap();
    assert_eq!(
        serde_json::to_value(crate::widgets::publication(&core.store, at).unwrap()).unwrap(),
        serde_json::to_value(app_rules::views::widgets::project(&workspace, &school, at).unwrap())
            .unwrap(),
    );
}

/// The desktop builds the finder before the first search: the catalog of the
/// year the planner opens on, which that search then reuses instead of
/// building its own.
#[test]
fn preparing_the_finder_builds_the_catalog_the_planners_first_search_reuses() {
    let store = seeded_store("prepare-finder");
    let core = Core::new(store.clone(), auth());
    assert!(core.finder.built().is_none());
    core.prepare_finder().unwrap();
    let prepared = core.finder.built().expect("prepared catalog");
    let overview = core
        .schedule_query(vec![query::WorkspaceQuery::WorkspaceOverview {
            term: String::new(),
        }])
        .unwrap();
    let Some(query::WorkspaceQueryResult::WorkspaceOverview(overview)) =
        overview.values.into_iter().next()
    else {
        panic!("no overview");
    };
    // The year the planner opens on, in the quarter of the seeded course.
    let year = &overview.courses_term[..4];
    let request = json!({"year":year.parse::<u16>().unwrap(),"term":format!("{year}-3Q")});
    let page = core
        .finder_query(serde_json::from_value(request).unwrap())
        .unwrap();
    assert!(page.stored > 0);
    assert!(Arc::ptr_eq(&prepared, &core.finder.built().unwrap()));
}

/// Personal courses need no school feed. Editing their marked sessions must
/// preserve identity, even with an earlier quarter whose calendar is unknown.
#[test]
fn marked_exam_edits_keep_identity_across_terms_and_read_models() {
    use app_rules::views::query::{WorkspaceQuery, WorkspaceQueryResult};
    fn edit(
        key: &str,
        date: Option<&str>,
        times: Option<(&str, &str)>,
        room: Option<&str>,
    ) -> WorkspaceIntent {
        WorkspaceIntent::EditExam {
            exam_key: key.into(),
            date: date.map(str::to_owned),
            start_time: times.map(|(start, _)| start.into()),
            end_time: times.map(|(_, end)| end.into()),
            room: room.map(str::to_owned),
            if_changed: false,
        }
    }
    let store = store("marked-exams");
    let core = Core::new(store.clone(), auth());
    let mutate = |intent| crate::workspace::tests::mutate(&core.workspace, intent);
    let mut profile = core.workspace.read_back().unwrap().workspace["academicProfile"].clone();
    profile["years"] = json!([{"academicYear":2026,"quarterStarts":{
        "1Q":"2026-04-01","2Q":"2026-06-01","3Q":"2026-10-01","4Q":"2026-12-01"
    }}]);
    store
        .put_workspace_setting("academicProfile", profile)
        .unwrap();
    mutate(WorkspaceIntent::SaveCourse {
        draft: json!({"title":"Old personal course","meetings":[]}),
        term_id: "2025-1Q".into(),
        editing: None,
    });
    let added = mutate(WorkspaceIntent::SaveCourse {
        draft: json!({"title":"Personal seminar","meetings":[{
            "days":[1],"periods":[],"startTime":"08:50","endTime":"10:30","room":"Studio"
        }]}),
        term_id: "2026-1Q".into(),
        editing: None,
    });
    let course = added.workspace["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|course| course["title"] == "Personal seminar")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    store
        .put_user_record(
            "plan_items",
            json!({
                "kind":"plan-item","termId":"2026-2Q","courseId":course,"state":"planned"
            }),
        )
        .unwrap();
    mutate(WorkspaceIntent::SelectTerm {
        term_id: "2026-3Q".into(),
    });
    mutate(WorkspaceIntent::UpdateSettings {
        shown: None,
        edited: json!({"notifications": {
            "classes": false,
            "exams": true,
            "quizzes": true,
            "examLeadMinutes": 10,
            "assignments": false
        }}),
    });
    let first = format!("{course}-weekly-0850-1030-2026-04-20");
    let second = format!("{course}-weekly-0850-1030-2026-06-08");
    let detail_at = |now: &str| {
        let answer = core
            .schedule_query(vec![WorkspaceQuery::CourseDetail {
                course_id: course.clone(),
                now: now.into(),
            }])
            .unwrap();
        let WorkspaceQueryResult::CourseDetail(view) = &answer.values[0] else {
            panic!("expected course detail");
        };
        view.clone()
    };
    // Before every session the test moves, so none is over.
    let detail = || detail_at("2026-04-01T00:00:00+09:00");
    let first_exam = || {
        let mut exams = detail().exams.into_iter();
        exams.find(|exam| exam.key == first).unwrap()
    };
    // A quiz mark survives schedule edits; clearing a correction follows the
    // source again without turning the quiz back into a normal class.
    let mark = "quiz";
    mutate(WorkspaceIntent::MarkSession {
        key: first.clone(),
        mark: mark.into(),
    });
    // It cannot end before it starts, as no published exam can.
    let reversed = edit(&first, None, Some(("18:00", "17:00")), None);
    assert!(core.workspace.commit(reversed).is_err());
    mutate(edit(
        &first,
        Some("2026-10-05"),
        Some(("10:45", "12:25")),
        Some("New room"),
    ));
    let exam = first_exam();
    assert_eq!(
        (
            exam.kind.as_str(),
            exam.date.as_str(),
            exam.start_time.as_deref(),
            exam.end_time.as_deref(),
            exam.room.as_str(),
        ),
        (mark, "2026-10-05", Some("10:45"), Some("12:25"), "New room")
    );
    assert!(exam.edited);
    mutate(edit(&first, None, None, None));
    let exam = first_exam();
    assert_eq!(
        (
            exam.kind.as_str(),
            exam.date.as_str(),
            exam.start_time.as_deref(),
            exam.end_time.as_deref(),
            exam.room.as_str(),
        ),
        (mark, "2026-04-20", Some("08:50"), Some("10:30"), "Studio")
    );
    assert!(!exam.edited);
    // The course page leaves the session out once it ends, not before.
    let listed = |now: &str| detail_at(now).exams.iter().any(|exam| exam.key == first);
    assert!(listed("2026-04-20T10:29:00+09:00"));
    assert!(!listed("2026-04-20T10:30:00+09:00"));
    // No commit announces that end, so the answer says when it expires: a
    // shell holding it reads again from then.
    let valid_until = core
        .schedule_query(vec![WorkspaceQuery::CourseDetail {
            course_id: course.clone(),
            now: "2026-04-20T10:29:00+09:00".into(),
        }])
        .unwrap()
        .valid_until
        .unwrap();
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(&valid_until).unwrap(),
        chrono::DateTime::parse_from_rfc3339("2026-04-20T10:30:00+09:00").unwrap()
    );
    // Two source quarters move into one reminder window. With no official
    // exams, scanning only the current/selected quarter necessarily misses one.
    for (key, start, end) in [(&first, "08:50", "10:30"), (&second, "10:45", "12:25")] {
        mutate(WorkspaceIntent::MarkSession {
            key: key.clone(),
            mark: "exam".into(),
        });
        mutate(edit(
            key,
            Some("2026-10-05"),
            Some((start, end)),
            Some("New room"),
        ));
    }
    assert!(detail().exams.iter().any(|exam| exam.key == second));
    let answer = core
        .schedule_query(vec![WorkspaceQuery::LectureSearch {
            term: None,
            query: "Personal seminar".into(),
        }])
        .unwrap();
    let WorkspaceQueryResult::LectureSearch(found) = &answer.values[0] else {
        panic!("expected search results");
    };
    assert!(found.exam_keys.contains(&second));
    let (workspace, school, _) = store
        .view(&changes::loaded_fields(WorkspaceChange::ALL))
        .unwrap();
    let at = |time: &str| chrono::DateTime::parse_from_rfc3339(time).unwrap();
    let plan = app_rules::schedule::reminders::notification_plan(
        &workspace,
        &school,
        at("2026-10-05T08:00:00+09:00"),
        at("2026-10-05T11:00:00+09:00"),
    )
    .unwrap();
    assert_eq!(plan.items.len(), 2);
    for key in [&first, &second] {
        assert!(plan
            .items
            .iter()
            .any(|item| item.key == format!("class:{key}")));
    }
    mutate(WorkspaceIntent::RemoveExam {
        exam_key: second.clone(),
    });
    let error = core
        .workspace
        .commit(edit(&second, None, None, None))
        .unwrap_err();
    // A disappeared mark is a specific domain failure.
    assert_eq!(
        error::CoreFailure::of(&error).code,
        error::ErrorCode::ExamUnavailable,
    );
    drop(core);
}
