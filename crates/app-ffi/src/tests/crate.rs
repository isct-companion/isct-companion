//! The SDK as a shell uses it: a real Core over a temporary folder, with
//! stand-ins for the ports only a phone has.
use super::*;
use crate::{
    ports::{CloudObject, NativeCloud, NativeVault, PlatformPorts},
    types::*,
};
use app_core::sync;
use serde_json::json;
use std::{
    collections::HashMap,
    future::Future,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
fn refused<T>(result: &Result<T, SdkError>, code: ErrorCode) -> bool {
    matches!(result, Err(SdkError::Failed { failure }) if failure.code == code)
}
static NEXT: AtomicU64 = AtomicU64::new(1);
#[derive(Default)]
struct Vault(Mutex<HashMap<String, String>>);
impl NativeVault for Vault {
    fn load(&self, a: String) -> Result<Option<String>, SdkError> {
        Ok(self.0.lock().unwrap().get(&a).cloned())
    }
    fn store(&self, a: String, s: String) -> Result<(), SdkError> {
        self.0.lock().unwrap().insert(a, s);
        Ok(())
    }
    fn delete(&self, a: String) -> Result<(), SdkError> {
        self.0.lock().unwrap().remove(&a);
        Ok(())
    }
}
/// A folder no other test has. Nothing is there yet.
fn folder() -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "isct-sdk-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}
/// A session under `root`, offline and without a cloud.
fn config(root: &std::path::Path) -> SessionConfig {
    SessionConfig {
        data_directory: root.join("data").to_string_lossy().into(),
        files_directory: root.join("files").to_string_lossy().into(),
        app_version: "1.0.0".into(),
        initial_network: SyncNetwork::Offline,
        start_suspended: false,
        cloud_providers: vec![],
        authorized_cloud_providers: vec![],
        device_name: None,
    }
}

#[derive(Default)]
struct Ports {
    vault: Option<Arc<dyn NativeVault>>,
    browser: Option<Arc<dyn crate::ports::NativeBrowser>>,
    platform: Option<PlatformPorts>,
}

/// The system sign-ins and the browser no test reaches.
struct NoSignIn;
#[async_trait::async_trait]
impl crate::ports::NativeWebAuthSession for NoSignIn {
    async fn authenticate(&self, _: String, _: String) -> Result<String, SdkError> {
        Err(SdkError::new(ErrorCode::Cancelled, "no sign-in here"))
    }
    async fn cancel(&self) {}
}
#[async_trait::async_trait]
impl crate::ports::NativeBrowserOpener for NoSignIn {
    async fn open_url(&self, _: String) -> Result<(), SdkError> {
        Err(SdkError::new(ErrorCode::Cancelled, "no browser here"))
    }
}

/// What an iPhone brings, with `cloud` as its iCloud.
fn iphone(cloud: Option<Arc<dyn NativeCloud>>) -> PlatformPorts {
    PlatformPorts::Ios {
        cloud,
        web_auth: Arc::new(NoSignIn),
        google_client_id: None,
    }
}

async fn open(config: SessionConfig, ports: Ports) -> Result<Arc<Session>, SdkError> {
    Session::open(
        config,
        ports.vault.unwrap_or_else(|| Arc::new(Vault::default())),
        ports.browser,
        None,
        ports.platform.unwrap_or_else(|| iphone(None)),
    )
    .await
}

/// The first event `wanted` takes, past the ones Core sends of its own accord.
async fn next_event<T>(stream: &Subscription, wanted: impl Fn(CoreEvent) -> Option<T>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let StreamUpdate::Event { event, .. } = stream.next().await.unwrap() else {
                panic!("the stream lost events")
            };
            if let Some(found) = wanted(event) {
                return found;
            }
        }
    })
    .await
    .expect("the event did not arrive")
}

/// What a commit changed, and how its event names it.
struct Commit {
    source: WorkspaceChangeSource,
    changes: Vec<WorkspaceChange>,
    seq: u64,
}

fn commit_event(event: CoreEvent) -> Option<Commit> {
    match event {
        CoreEvent::WorkspaceChanged { source, changes, seq } => {
            Some(Commit { source, changes, seq })
        }
        _ => None,
    }
}

async fn set_drive(session: &Session, on: bool) -> SyncState {
    session
        .set_cloud_enabled(CloudProvider::GoogleDrive, on)
        .await
        .unwrap()
}

// Session drops its runtime on a finalizer thread. Keep the last Inner here
// so its SQLite handles close before a test reopens or removes the folder.
async fn close_session(session: Arc<Session>) {
    session.shutdown().await.unwrap();
    let inner = session.inner.clone();
    drop(session);
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while Arc::strong_count(&inner) > 1 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("session finalizer still owns the test folder");
}

struct Fixture {
    root: std::path::PathBuf,
    session: Arc<Session>,
}
impl Fixture {
    async fn new() -> Self {
        Self::with_cloud(None).await
    }
    async fn with_cloud(cloud: Option<Arc<dyn crate::ports::NativeCloud>>) -> Self {
        let providers = if cloud.is_some() {
            vec![CloudProvider::Icloud]
        } else {
            vec![]
        };
        let root = folder();
        let session = open(
            SessionConfig {
                cloud_providers: providers.clone(),
                authorized_cloud_providers: providers,
                device_name: Some("Test device".into()),
                ..config(&root)
            },
            Ports {
                platform: Some(iphone(cloud)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        Self { root, session }
    }
    /// The workspace fields `fields` names, as a screen's `records` query
    /// reads them.
    async fn records(&self, fields: &[&str]) -> serde_json::Value {
        let snapshot = self
            .query(vec![WorkspaceQuery::Records {
                fields: fields.iter().map(|field| (*field).into()).collect(),
            }])
            .await;
        match snapshot.values.into_iter().next() {
            Some(WorkspaceQueryResult::Records(records)) => records.0,
            _ => panic!("wrong query result"),
        }
    }
    async fn query(&self, queries: Vec<WorkspaceQuery>) -> ScheduleSnapshot {
        self.session.schedule_query(queries).await.unwrap()
    }

    async fn commit(&self, intent: WorkspaceIntent) -> Result<WorkspaceCommit, SdkError> {
        self.session.commit(intent).await
    }
    /// Core publishes only writes that change rows, so this imports the
    /// session's own backup with a weekly event the device does not have yet,
    /// as the device `by` saved it.
    async fn import_event(&self, id: &str, by: &str) {
        let backup = self.session.export_backup().await.unwrap();
        let mut document: serde_json::Value = serde_json::from_str(&backup).unwrap();
        document["tables"]["personal_events"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": id,
                "rev": 1,
                "updatedAt": "2026-10-13T01:00:00Z",
                "updatedBy": by,
                "source": {"provider": "manual"},
                "title": id,
                "kind": "event",
                "termId": "2026-3Q",
                "room": "",
                "days": [1],
                "startTime": "10:00",
                "endTime": "11:00"
            }));
        self.session
            .import_backup(document.to_string())
            .await
            .unwrap();
    }
    async fn has_event(&self, id: &str) -> bool {
        self.records(&["events"]).await["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["id"] == id)
    }
    /// A wait for a commit of `year`, which Core holds until the gate is
    /// notified once it has admitted it.
    fn held_commit(
        &self,
        year: i32,
    ) -> (impl Future<Output = Result<u64, SdkError>> + '_, Arc<tokio::sync::Notify>) {
        let gate = Arc::new(tokio::sync::Notify::new());
        let release = gate.clone();
        let wait = self.session.run(move |inner| async move {
            release.notified().await;
            let commit = inner.core.workspace.commit(
                app_core::workspace::WorkspaceIntent::SetStudyProfile {
                    admission_year: Some(year),
                    study_enrollments: Vec::new(),
                },
            )?;
            Ok(commit.seq)
        });
        (wait, gate)
    }
    async fn finish(self) {
        close_session(self.session).await;
        std::fs::remove_dir_all(self.root).unwrap()
    }
}
#[tokio::test]
async fn commits_and_core_queries_cross_the_typed_boundary() {
    let f = Fixture::new().await;
    let events = f.session.subscribe().unwrap();
    let mutation = WorkspaceIntent::SetStudyProfile {
        admission_year: Some(2026),
        study_enrollments: Vec::new(),
    };
    let committed = f.commit(mutation.clone()).await.unwrap();
    assert_eq!(f.records(&[]).await["academicProfile"]["admissionYear"], 2026);
    // Sync snapshots stream on the same channel; the mutation's own event is
    // the workspace change.
    let told = next_event(&events, commit_event).await;
    assert!(matches!(told.source, WorkspaceChangeSource::UserIntent));
    assert_eq!(told.seq, committed.seq);
    assert!(json!(told.changes)
        .as_array()
        .unwrap()
        .contains(&json!("settings")));
    // The commit answers the changes its event names.
    assert_eq!(json!(committed.changes), json!(told.changes));
    // The same intent again changes no row. Independent sync progress may
    // arrive after the mutation's event; a write that changed nothing must
    // emit no additional workspace change.
    assert!(f.commit(mutation).await.unwrap().changes.is_empty());
    let another = next_event(&events, commit_event);
    assert!(tokio::time::timeout(std::time::Duration::from_millis(20), another)
        .await
        .is_err());
    let result = f
        .query(vec![
            WorkspaceQuery::Today {
                now: "2026-10-15T09:00:00+09:00".into(),
            },
            WorkspaceQuery::TaskView {
                now: "2026-10-15T09:00:00+09:00".into(),
            },
        ])
        .await;
    assert_eq!(result.values.len(), 2);
    let later = WorkspaceIntent::SetStudyProfile {
        admission_year: Some(2027),
        study_enrollments: Vec::new(),
    };
    assert!(f.commit(later).await.unwrap().seq > committed.seq);
    f.finish().await;
}

#[tokio::test]
async fn study_profile_and_teaching_calendar_cross_ffi_and_invalid_edits_roll_back() {
    let f = Fixture::new().await;
    let admitted = |year, term: &str| WorkspaceIntent::SetStudyProfile {
        admission_year: Some(year),
        study_enrollments: vec![StudyEnrollment {
            stage: StudyStage::Professional,
            entry_kind: StudyEntryKind::Regular,
            entry_grade: Some(1),
            admitted_term: term.into(),
        }],
    };
    f.commit(admitted(2026, "2026-3Q")).await.unwrap();
    let mut periods: Vec<TeachingPeriod> =
        crate::json::project(app_core::views::default_teaching_periods()).unwrap();
    assert_eq!(periods[5].periods, [11, 12]);
    periods[5].start_time = "20:00".into();
    periods[5].end_time = "21:40".into();
    let shown = f.records(&[]).await["academicProfile"].clone();
    let mut profile = shown.clone();
    profile["teachingPeriods"] = serde_json::to_value(&periods).unwrap();
    f.commit(WorkspaceIntent::EditAcademicProfile {
        shown: JsonValue(shown),
        edited: JsonValue(profile.clone()),
    })
    .await
    .unwrap();
    let saved_records = f.records(&["exceptions"]).await;
    assert!(saved_records["exceptions"].is_array());
    assert_eq!(profile["admissionYear"], 2026);
    assert_eq!(saved_records["academicProfile"], profile);
    assert_eq!(
        profile["studyEnrollments"],
        json!([{
            "stage":"professional","entryKind":"regular","entryGrade":1,"admittedTerm":"2026-3Q"
        }])
    );

    // Foreign vectors can have a shape Core's fixed pair cannot represent.
    let shown = profile.clone();
    profile["teachingPeriods"][5]["periods"] = json!([11, 12, 13]);
    let invalid = f
        .commit(WorkspaceIntent::EditAcademicProfile {
            shown: JsonValue(shown),
            edited: JsonValue(profile),
        })
        .await;
    assert!(refused(&invalid, ErrorCode::InvalidInput));
    let invalid = f.commit(admitted(2027, "2027-spring")).await;
    assert!(refused(&invalid, ErrorCode::StudyAdmissionTerm));
    assert_eq!(f.records(&["exceptions"]).await, saved_records);
    let queried = f.query(vec![WorkspaceQuery::TeachingPeriods]).await;
    let WorkspaceQueryResult::TeachingPeriods(resolved) = &queried.values[0] else {
        panic!("wrong query result")
    };
    assert_eq!(resolved[5].periods, vec![11, 12]);
    assert_eq!(resolved[5].start_time, "20:00");
    assert_eq!(resolved[5].end_time, "21:40");
    f.finish().await;
}

#[tokio::test]
async fn expiration_before_the_first_poll_stops_only_the_named_opportunity() {
    use std::time::Duration;
    let f = Fixture::new().await;
    // Hold the session's workers so the OS callback wins deterministically.
    let mut release = Vec::new();
    for _ in 0..f.session.inner.handle.metrics().num_workers() {
        let (ready, waiting) = tokio::sync::oneshot::channel();
        let (send, receive) = std::sync::mpsc::channel::<()>();
        release.push(send);
        f.session.inner.handle.spawn(async move {
            ready.send(()).unwrap();
            let _ = receive.recv_timeout(Duration::from_secs(5));
        });
        tokio::time::timeout(Duration::from_secs(3), waiting)
            .await
            .unwrap()
            .unwrap();
    }
    let begin = || {
        f.session
            .begin_background_opportunity("local".into(), 60, false)
    };
    let operation = begin().unwrap();
    assert!(refused(&begin(), ErrorCode::InvalidInput));
    f.session
        .end_background_opportunity("other".into())
        .unwrap();
    assert!(!operation.cancellation.is_cancelled());
    f.session
        .end_background_opportunity("local".into())
        .unwrap();
    assert!(operation.cancellation.is_cancelled());
    drop(release);
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(3), operation.await_result())
            .await
            .unwrap()
            .unwrap(),
        OperationResult::BackgroundOpportunity { finished: false }
    ));
    // Once settled, the name is free and carries no stale cancellation.
    let next = begin().unwrap();
    assert!(!next.cancellation.is_cancelled());
    f.finish().await;
}

#[tokio::test]
async fn shutdown_stops_cancellable_work_even_after_the_shell_dropped_its_handle() {
    let f = Fixture::new().await;
    let (stopped, observed) = tokio::sync::oneshot::channel();
    let operation = f
        .session
        .start(true, move |_, _, cancel| async move {
            cancel.cancelled().await;
            stopped.send(()).unwrap();
            Err(SdkError::new(ErrorCode::Cancelled, "told to stop"))
        })
        .unwrap();
    drop(operation);
    f.session
        .shutdown_with_timeout(std::time::Duration::from_secs(3))
        .await
        .unwrap();
    observed.await.unwrap();
    f.finish().await;
}

#[tokio::test]
async fn a_dropped_wait_does_not_abort_an_admitted_transaction() {
    let f = Fixture::new().await;
    let events = f.session.subscribe().unwrap();
    let (wait, gate) = f.held_commit(2025);
    // The first poll admits the work; then the shell's task is cancelled.
    assert!(tokio::time::timeout(std::time::Duration::from_millis(5), wait)
        .await
        .is_err());
    gate.notify_one();
    next_event(&events, commit_event).await;
    assert_eq!(f.records(&[]).await["academicProfile"]["admissionYear"], 2025);
    f.finish().await;
}

#[tokio::test]
async fn a_detached_operation_settles_for_its_status() {
    let f = Fixture::new().await;
    let gate = Arc::new(tokio::sync::Notify::new());
    let release = gate.clone();
    let operation = f
        .session
        .start(false, move |_, _, _| async move {
            release.notified().await;
            Ok(OperationResult::BackgroundOpportunity { finished: true })
        })
        .unwrap();
    assert!(!operation.cancel().unwrap());
    operation.detach().unwrap();
    assert!(refused(&operation.await_result().await, ErrorCode::Cancelled));
    assert!(matches!(operation.status().unwrap(), OperationStatus::Pending));
    gate.notify_one();
    let mut receiver = operation.receiver.clone();
    receiver.wait_for(Option::is_some).await.unwrap();
    assert!(matches!(operation.status().unwrap(), OperationStatus::Completed { .. }));
    f.finish().await;
}
#[tokio::test]
async fn stream_lag_and_disposal_are_recoverable() {
    let f = Fixture::new().await;
    let stream = f.session.subscribe().unwrap();
    for version in 0..260 {
        let event = CoreEvent::CatalogChanged { year: 2026, version };
        f.session.inner.events.publish(event).unwrap();
    }
    assert!(matches!(stream.next().await.unwrap(), StreamUpdate::SnapshotRequired { .. }));
    assert!(f.records(&[]).await.is_object());
    stream.unsubscribe().unwrap();
    assert!(refused(&stream.next().await, ErrorCode::Stopped));
    f.finish().await;
}
#[tokio::test]
async fn shutdown_keeps_a_started_commit_across_a_timeout_and_then_closes() {
    let f = Fixture::new().await;
    let (write, gate) = f.held_commit(2024);
    let mut write = Box::pin(write);
    assert!(futures_util::poll!(write.as_mut()).is_pending());
    let cancellable = f
        .session
        .start(true, |_, _, cancel| async move {
            cancel.cancelled().await;
            Err(SdkError::new(ErrorCode::Cancelled, "told to stop"))
        })
        .unwrap();
    // An expired wait detaches only itself: the drain still owns the started
    // commit, while cooperative work is told to stop.
    assert!(refused(
        &f.session
            .shutdown_with_timeout(std::time::Duration::from_millis(5))
            .await,
        ErrorCode::Timeout
    ));
    assert!(refused(&cancellable.await_result().await, ErrorCode::Cancelled));
    gate.notify_one();
    f.session.shutdown().await.unwrap();
    assert!(write.await.is_ok());
    // Shutdown can be repeated, and the closed session refuses new work.
    f.session.shutdown().await.unwrap();
    assert!(refused(
        &f.commit(WorkspaceIntent::MarkTimetableReviewed).await,
        ErrorCode::Stopped
    ));
    assert!(refused(&f.session.subscribe(), ErrorCode::Stopped));
    assert!(refused(&f.session.app_update(), ErrorCode::Stopped));
    assert!(refused(&f.session.set_app_update_aside("1.0.0".into()), ErrorCode::Stopped));
    assert!(refused(&f.session.cancel_hand_in("old".into()), ErrorCode::Stopped));
    assert!(refused(&f.session.begin_matrix_camera(), ErrorCode::Stopped));
    assert!(refused(&f.session.suspend(), ErrorCode::Stopped));
    assert!(refused(&f.session.resume(), ErrorCode::Stopped));
    assert!(refused(&f.session.sync_hint(Hint::Background), ErrorCode::Stopped));
    assert!(refused(&f.session.deadline_reached(0), ErrorCode::Stopped));
    assert!(refused(&f.session.end_background_opportunity("old".into()), ErrorCode::Stopped));
    assert!(refused(
        &f.session.reset_preview(ResetRequest::Everything).await,
        ErrorCode::Stopped
    ));
    assert!(refused(&f.session.reset(ResetRequest::Everything).await, ErrorCode::Stopped));
    f.finish().await;
}
#[tokio::test]
async fn callback_failure_and_worker_panic_settle_without_killing_the_process() {
    let f = Fixture::new().await;
    let bad = f
        .session
        .run::<(), _, _>(|_| async move { panic!("test-only owned worker panic") });
    assert!(refused(&bad.await, ErrorCode::Internal));
    // Core still answers after the worker's panic.
    assert!(f.session.school_session().await.is_ok());
    f.finish().await;
}
#[cfg(not(feature = "ocr"))]
#[tokio::test]
async fn disabled_ocr_answers_unavailable() {
    let f = Fixture::new().await;
    assert!(refused(
        &f.session
            .scan_matrix(vec![1, 2, 3])
            .unwrap()
            .await_result()
            .await,
        ErrorCode::Unavailable
    ));
    f.finish().await;
}
#[test]
fn generated_contract_preserves_intents_and_fixed_arrays() {
    let value = json!({"kind":"saveEvent","draft":{
        "title":"Seminar","days":[2],"startTime":"18:00","endTime":"19:00","room":"W1","color":null
    },"termId":"2026-3Q","editing":null});
    let ffi: WorkspaceIntent = serde_json::from_value(value.clone()).unwrap();
    let core: app_core::workspace::WorkspaceIntent = crate::json::project_input(ffi).unwrap();
    assert_eq!(serde_json::to_value(core).unwrap(), value);
    let bad = WorkspaceQuery::IntensiveDays {
        from: "2026-10-15".into(),
        to: "2026-10-16".into(),
        periods: vec![1, 2, 3],
    };
    assert!(refused(
        &crate::json::project_input::<_, app_core::views::WorkspaceQuery>(bad),
        ErrorCode::InvalidInput
    ));
    // The same mismatch on the way out is Core's fault, not the caller's.
    assert!(refused(&crate::json::project::<_, [u8; 2]>(vec![1]), ErrorCode::Internal));
}

#[test]
fn a_school_session_event_crosses_the_ffi_types_unchanged() {
    use app_core::school as core;
    let unavailable = core::SchoolProfileSession {
        sign_out_pending: false,
        refusal_unsaved: false,
        state: core::SchoolSessionState::Unavailable,
        presentation: core::SignInPresentation {
            state_key: "schoolSession.state.unavailableRetry".into(),
            reason_key: Some("schoolSession.problem.network".into()),
            recovery: vec![core::SignInRecovery::Retry],
            time: Some("2026-11-20T04:30:00Z".parse().unwrap()),
            retry_waits: false,
        },
        problem: Some(core::SchoolSignInProblem {
            kind: core::SchoolSignInProblemKind::Network,
            message: "connection lost".into(),
        }),
        maintenance: None,
    };
    let not_configured = core::SchoolProfileSession {
        state: core::SchoolSessionState::NotConfigured,
        presentation: core::SignInPresentation {
            state_key: "common.notConnected".into(),
            reason_key: None,
            recovery: Vec::new(),
            time: None,
            retry_waits: false,
        },
        problem: None,
        ..unavailable.clone()
    };
    let snapshot = core::SchoolSessionSnapshot {
        revision: 7,
        profiles: core::SchoolSessionProfiles {
            science: not_configured,
            tokyo_tech: unavailable,
        },
    };
    let sent = json!(snapshot);
    let told = app_core::events::CoreEvent::SchoolSession(snapshot);
    let CoreEvent::SchoolSession { snapshot } = told.try_into().unwrap() else {
        panic!("another event")
    };
    assert_eq!(json!(snapshot), sent);
}

/// The sync types are renamed for the shells (`SyncView`, `SyncNetwork`, …)
/// and carry timestamps as text; the JSON both sides agree on must not change.
#[test]
fn sync_snapshots_and_hints_cross_the_renamed_ffi_types() {
    let retry = chrono::DateTime::parse_from_rfc3339("2026-10-20T03:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let snapshot = sync::SyncSnapshot {
        generation: 3,
        resetting: false,
        attention: sync::SyncAttention {
            primary: Some(sync::SyncWork::Held { run: "run-1".into() }),
            problem: Some(sync::SyncAttentionProblem::Account {
                profile: app_core::school::SchoolAuthProfile::TokyoTech,
                presentation: None,
            }),
            busy: false,
        },
        runs: vec![sync::RunView {
            run: "run-1".into(),
            dataset: "lms.course".into(),
            label: sync::Label {
                key: "sync.dataset.lms.course".into(),
                args: [("term".into(), Some("2026-3Q".into()))].into(),
            },
            priority: sync::Priority::Interactive,
            done: 4,
            total: Some(9),
            current: None,
            scope: Some("123".into()),
            retry: None,
            held: Some(sync::Held::Backoff { until: retry }),
            failure: Some(sync::SyncFailure {
                kind: "http-503".into(),
                reason: sync::Label {
                    key: "syncStatus.failure.serverFailed".into(),
                    args: [("status".into(), Some("503".into()))].into(),
                },
                keys_failed: 1,
                retry_at: Some(retry),
                explanation: None,
                detail: Some("grades: parse".into()),
            }),
        }],
        sources: vec![],
        // A status with data in its state, and its times as text.
        references: vec![sync::ReferenceStatus {
            kind: "calendar".into(),
            year: Some(2026),
            status: sync::DataStatus {
                state: sync::DataState::Waiting { held: sync::Held::Cellular },
                checked_at: Some(retry),
                changed_at: None,
            },
        }],
    };
    let sent = json!(snapshot);
    let told = app_core::events::CoreEvent::SyncSnapshot(snapshot);
    let CoreEvent::SyncSnapshot { snapshot } = told.try_into().unwrap() else {
        panic!("another event")
    };
    assert_eq!(json!(snapshot), sent);

    let hint = Hint::Open {
        view: SyncView::Course { lms_course_id: 123 },
    };
    let core_hint: sync::Hint = crate::json::project_input(hint).unwrap();
    assert_eq!(
        core_hint,
        sync::Hint::Open {
            view: sync::View::Course { lms_course_id: 123 }
        }
    );
    let network: sync::Hint =
        crate::json::project_input(Hint::Network { network: SyncNetwork::Cellular }).unwrap();
    assert_eq!(network, sync::Hint::Network { network: sync::Network::Cellular });
}

#[test]
fn school_outcomes_project_into_the_generated_ffi_types() {
    let outcome = app_core::sync::IngestOutcome {
        site: app_core::school::SchoolSite::ScienceLms,
        kind: "courses".into(),
        state: app_core::sync::IngestState::Error,
        changed: 2,
        message: "partial result".into(),
    };
    let outcomes: Vec<IngestOutcome> = crate::json::project(vec![outcome]).unwrap();
    assert!(matches!(outcomes[0].state, IngestState::Error));
    assert_eq!(outcomes[0].changed, 2);
    let unavailable: IngestOutcome = crate::json::project(app_core::sync::IngestOutcome {
        site: app_core::school::SchoolSite::Kyomu,
        kind: "gpa".into(),
        state: app_core::sync::IngestState::Unavailable,
        changed: 0,
        message: "This page is not offered to this account.".into(),
    })
    .unwrap();
    assert!(matches!(unavailable.state, IngestState::Unavailable));
    assert_eq!(unavailable.changed, 0);
}

#[tokio::test]
async fn backup_import_restores_through_the_journal_without_a_cloud_store() {
    let f = Fixture::new().await;
    let events = f.session.subscribe().unwrap();
    for invalid in ["{", "{}"] {
        let result = f.session.import_backup(invalid.into()).await;
        assert!(refused(&result, ErrorCode::CloudFormat), "{result:?}");
    }
    f.import_event("restored-event", "other-device").await;
    // The journal publishes its own state around the restore; the import
    // itself is the workspace change.
    let told = next_event(&events, commit_event).await;
    assert!(matches!(told.source, WorkspaceChangeSource::CloudRestore));
    assert!(json!(told.changes)
        .as_array()
        .unwrap()
        .contains(&json!("events")));
    assert!(f.has_event("restored-event").await);
    f.finish().await;
}
struct BrokenVault;
impl NativeVault for BrokenVault {
    fn load(&self, _: String) -> Result<Option<String>, SdkError> {
        Err(SdkError::new(ErrorCode::Callback, "test native callback"))
    }
    fn store(&self, _: String, _: String) -> Result<(), SdkError> {
        Err(SdkError::new(ErrorCode::Callback, "test native callback"))
    }
    fn delete(&self, _: String) -> Result<(), SdkError> {
        Err(SdkError::new(ErrorCode::Callback, "test native callback"))
    }
}
#[tokio::test]
async fn callback_errors_keep_their_category_and_last_session_drop_releases_ports() {
    let root = folder();
    let vault = Arc::new(BrokenVault);
    let weak = Arc::downgrade(&vault);
    let session = open(
        config(&root),
        Ports {
            vault: Some(vault.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    drop(vault);
    let result = session
        .connect_school(
            SchoolAuthProfile::TokyoTech,
            SchoolCredentials {
                username: "fixture".into(),
                password: "not-a-real-password".into(),
                otp_secret: String::new(),
                matrix: "A".repeat(70),
            },
        )
        .await;
    assert!(refused(&result, ErrorCode::Callback), "{result:?}");
    drop(session);
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while weak.strong_count() > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await
        }
    })
    .await
    .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}
#[derive(Default)]
struct BrowserFixture(Mutex<Option<Arc<crate::ports::BrowserEvents>>>);
#[async_trait::async_trait]
impl crate::ports::NativeBrowser for BrowserFixture {
    fn ensure_apart(
        &self,
        _: BrowserId,
        _: String,
        _: Vec<crate::types::SchoolSite>,
    ) -> Result<(), SdkError> {
        Ok(())
    }
    async fn apart_cookies(
        &self,
        _: BrowserId,
    ) -> Result<Vec<crate::ports::WebCookieRead>, SdkError> {
        Ok(Vec::new())
    }
    fn attach(&self, e: Arc<crate::ports::BrowserEvents>) -> Result<(), SdkError> {
        *self.0.lock().unwrap() = Some(e);
        Ok(())
    }
    fn present(&self, _: Option<crate::types::SchoolWebSurface>) -> Result<(), SdkError> {
        Ok(())
    }
    fn ensure(&self, _: BrowserId, _: String) -> Result<(), SdkError> {
        Ok(())
    }
    fn dispatch(&self, _: crate::ports::BrowserCommand) -> Result<(), SdkError> {
        Ok(())
    }
    fn dispose(&self, _: BrowserId) -> Result<(), SdkError> {
        Ok(())
    }
    fn cover(&self, _: BrowserId, _: bool) -> Result<(), SdkError> {
        Ok(())
    }
    fn set_look(&self, _: Vec<String>) -> Result<(), SdkError> {
        Ok(())
    }
    fn shutdown(&self) -> Result<(), SdkError> {
        Err(SdkError::new(ErrorCode::Callback, "test shutdown failure"))
    }
}
#[tokio::test]
async fn shutdown_reports_native_failure_and_rejects_retained_browser_callbacks() {
    let f = Fixture::new().await;
    let browser = Arc::new(BrowserFixture::default());
    let session = open(
        config(&f.root.join("browser")),
        Ports {
            browser: Some(browser.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let events = browser.0.lock().unwrap().clone().unwrap();
    assert!(refused(&session.shutdown().await, ErrorCode::Callback));
    assert!(refused(&session.shutdown().await, ErrorCode::Callback));
    let browser_id = BrowserId {
        site: SchoolSite::ScienceLms,
        generation: 1,
    };
    assert!(refused(&events.history_changed(browser_id, true, false), ErrorCode::Stopped));
    drop(session);
    drop(events);
    drop(browser);
    f.finish().await;
}
#[cfg(feature = "ocr")]
#[tokio::test]
async fn closing_the_session_stops_a_camera_with_no_frames() {
    let f = Fixture::new().await;
    let camera = f.session.begin_matrix_camera().unwrap();
    f.session
        .shutdown_with_timeout(std::time::Duration::from_secs(3))
        .await
        .unwrap();
    assert!(matches!(
        futures_util::FutureExt::now_or_never(camera.completion()),
        Some(Err(_))
    ));
    f.finish().await;
}

#[cfg(feature = "ocr")]
#[tokio::test]
async fn ocr_progress_correlates_to_the_operation_and_bad_images_leave_core_usable() {
    let f = Fixture::new().await;
    let events = f.session.subscribe().unwrap();
    let operation = f.session.scan_matrix(vec![1, 2, 3]).unwrap();
    assert!(refused(&operation.await_result().await, ErrorCode::MatrixUnreadable));
    // Core's own events, such as a sync snapshot, may arrive first.
    let scanned = next_event(&events, |event| match event {
        CoreEvent::OcrProgress { operation_id, .. } => Some(operation_id),
        _ => None,
    });
    assert_eq!(scanned.await, operation.id());
    f.finish().await;
}

/// One CloudKit-like record shared by two sessions: each accepted write gets
/// a new tag, and a write against another tag is a conflict.
#[derive(Default)]
struct SharedRecords {
    objects: Mutex<HashMap<String, CloudObject>>,
    writes: AtomicU64,
    /// Another device replaces the record just before the next write lands.
    race_next_write: std::sync::atomic::AtomicBool,
}
#[async_trait::async_trait]
impl NativeCloud for SharedRecords {
    fn disconnect(&self, _: CloudProvider) -> Result<(), SdkError> {
        Ok(())
    }
    async fn read(&self, _: CloudProvider, name: String) -> Result<Option<CloudObject>, SdkError> {
        Ok(self.objects.lock().unwrap().get(&name).cloned())
    }
    async fn write(
        &self,
        _: CloudProvider,
        name: String,
        bytes: Vec<u8>,
        expected: Option<String>,
    ) -> Result<(), SdkError> {
        let attempt = self.writes.fetch_add(1, Ordering::SeqCst) + 1;
        let mut objects = self.objects.lock().unwrap();
        if self.race_next_write.swap(false, Ordering::SeqCst) {
            if let Some(object) = objects.get_mut(&name) {
                object.tag = format!("raced-{attempt}");
            }
        }
        if objects.get(&name).map(|o| o.tag.clone()) != expected {
            return Err(SdkError::new(ErrorCode::Conflict, "record changed"));
        }
        let tag = format!("tag-{attempt}");
        objects.insert(name, CloudObject { bytes, tag });
        Ok(())
    }
}

// A background pass can already own the queue. In that case the command
// acknowledges the request before the transfer has finished.
async fn transfer(session: &Session, direction: Direction) {
    let events = session.subscribe().unwrap();
    let mut state = session.sync_cloud(direction.clone()).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            assert!(state.providers.iter().all(|p| p.failure.is_none()), "{state:?}");
            let pending = state.tasks.iter().any(|task| {
                std::mem::discriminant(&task.direction) == std::mem::discriminant(&direction)
                    && task
                        .deliveries
                        .iter()
                        .any(|d| !matches!(d.status, DeliveryStatus::Completed))
            });
            if !pending {
                break;
            }
            events.next().await.unwrap();
            state = session.cloud_state().await.unwrap();
        }
    })
    .await
    .expect("cloud transfer did not finish");
}

/// The desktop and phone stand-ins share one record through the byte port:
/// what one uploads the other pulls, and a record replaced mid-write is
/// re-read and merged instead of overwritten.
#[tokio::test]
async fn sessions_sharing_one_cloud_record_load_each_others_data() {
    let record = Arc::new(SharedRecords::default());
    let mac = Fixture::with_cloud(Some(record.clone())).await;
    let phone = Fixture::with_cloud(Some(record.clone())).await;

    mac.import_event("mac-event", "mac").await;
    for session in [&mac.session, &phone.session] {
        session
            .set_cloud_enabled(CloudProvider::Icloud, true)
            .await
            .unwrap();
    }
    transfer(&mac.session, Direction::Upload).await;
    transfer(&phone.session, Direction::Pull).await;
    assert!(phone.has_event("mac-event").await);

    let before = record.writes.load(Ordering::SeqCst);
    record.race_next_write.store(true, Ordering::SeqCst);
    phone.import_event("phone-event", "phone").await;
    transfer(&phone.session, Direction::Upload).await;
    // The raced write was refused as a conflict and retried after a re-read.
    assert!(!record.race_next_write.load(Ordering::SeqCst));
    assert!(record.writes.load(Ordering::SeqCst) >= before + 2);
    transfer(&mac.session, Direction::Pull).await;
    assert!(mac.has_event("phone-event").await);

    mac.finish().await;
    phone.finish().await;
}

#[derive(Default)]
struct AccountTokens {
    decline: std::sync::atomic::AtomicBool,
    cancel: std::sync::atomic::AtomicBool,
    prompts: AtomicU64,
    signed_out: std::sync::atomic::AtomicBool,
}
#[async_trait::async_trait]
impl crate::ports::NativeDriveTokens for AccountTokens {
    async fn access_token(&self, scope: String, interactive: bool) -> Result<String, SdkError> {
        assert_eq!(scope, "https://www.googleapis.com/auth/drive.appdata");
        if interactive {
            self.prompts.fetch_add(1, Ordering::SeqCst);
        }
        if self.cancel.load(Ordering::SeqCst) {
            return Err(SdkError::new(ErrorCode::Cancelled, "closed"));
        }
        if self.decline.load(Ordering::SeqCst) {
            return Err(SdkError::new(ErrorCode::DriveSignInRequired, "consent declined"));
        }
        Ok("token".into())
    }
    fn sign_out(&self) -> Result<(), SdkError> {
        self.signed_out.store(true, Ordering::SeqCst);
        Ok(())
    }
}

/// Android has no iCloud store, only Drive through the OS account system.
/// Its session still has cloud sync; a declined sign-in leaves Drive off with
/// the reason, a closed prompt leaves it off without one, an accepted one
/// turns it on and is remembered across a restart without asking the OS
/// again, and turning Drive off signs out.
#[tokio::test]
async fn drive_signs_in_through_the_token_port_and_stays_authorized_after_restart() {
    let root = folder();
    let vault = Arc::new(Vault::default());
    let tokens = Arc::new(AccountTokens::default());
    let restart = || {
        open(
            SessionConfig {
                cloud_providers: vec![CloudProvider::GoogleDrive, CloudProvider::Icloud],
                ..config(&root)
            },
            Ports {
                vault: Some(vault.clone()),
                platform: Some(PlatformPorts::Android {
                    browser_opener: Arc::new(NoSignIn),
                    drive_tokens: tokens.clone(),
                }),
                ..Default::default()
            },
        )
    };
    let drive = |state: &SyncState| {
        let rows = state
            .providers
            .iter()
            .filter(|row| matches!(row.provider, CloudProvider::GoogleDrive))
            .collect::<Vec<_>>();
        assert_eq!(state.providers.len(), 1, "iCloud has no store here");
        (rows[0].enabled, rows[0].failure.as_ref().map(|it| it.code))
    };
    let session = restart().await.unwrap();
    assert!(session.capabilities().unwrap().cloud);
    assert_eq!(drive(&session.cloud_state().await.unwrap()), (false, None));

    tokens.decline.store(true, Ordering::SeqCst);
    let declined = set_drive(&session, true).await;
    let (enabled, reason) = drive(&declined);
    assert!(!enabled && !declined.automatic);
    assert_eq!(reason, Some(ErrorCode::DriveSignInRequired));

    tokens.decline.store(false, Ordering::SeqCst);
    tokens.cancel.store(true, Ordering::SeqCst);
    let cancelled = set_drive(&session, true).await;
    assert_eq!(drive(&cancelled), (false, None));

    tokens.cancel.store(false, Ordering::SeqCst);
    let state = set_drive(&session, true).await;
    assert_eq!(drive(&state), (true, None));
    assert_eq!(tokens.prompts.load(Ordering::SeqCst), 3);
    assert!(state.automatic);
    // No pass of its own: the tokens here are not Google's.
    session.set_cloud_automatic(false).await.unwrap();
    close_session(session).await;

    // The dropped session lets go of the data folder on its own thread; a
    // restart opens it once it did (one Core per folder).
    let session = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            match restart().await {
                Err(SdkError::Failed { failure }) if failure.code == ErrorCode::DataFolderInUse => {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await
                }
                opened => break opened.unwrap(),
            }
        }
    })
    .await
    .unwrap();
    let state = set_drive(&session, true).await;
    assert_eq!(drive(&state), (true, None));
    assert_eq!(
        tokens.prompts.load(Ordering::SeqCst),
        3,
        "a remembered sign-in does not prompt again"
    );
    let state = set_drive(&session, false).await;
    assert_eq!(drive(&state), (false, None));
    assert!(tokens.signed_out.load(Ordering::SeqCst));
    assert_eq!(vault.load("google-drive".into()).unwrap(), None);
    close_session(session).await;
    std::fs::remove_dir_all(root).unwrap();
}
