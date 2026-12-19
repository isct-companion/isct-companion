use super::*;
use serde_json::json;
use std::path::PathBuf;
use std::sync::{Arc, Barrier};

/// Why the fixture's submission service is missing.
const UNOPENED: &str = "The submission ledger has format 4, which this version cannot read (it reads 3); LMS writes are off";

fn agent_access(store: &DataStore, enabled: bool) {
    store
        .put_workspace_setting(
            "devicePreferences",
            json!({"agentAccess":{"enabled":enabled}}),
        )
        .unwrap();
}

struct Fixture {
    root: PathBuf,
    store: DataStore,
    files: crate::course_files::CourseFiles,
    /// Core's own planner, never started: it knows no account.
    sync: crate::plan::PlanEngine,
    /// Core's real sessions, with no network and no saved account.
    #[cfg(debug_assertions)]
    sessions: crate::school_session::SchoolSessions,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::made_folder("isct-agent");
        let store = DataStore::initialize_dir(root.clone()).unwrap().0;
        agent_access(&store, true);
        let files = crate::test_support::course_files(&store);
        let auth = Arc::new(crate::school_auth::SchoolAuthService::new(
            crate::test_support::NoVault,
        ));
        let sync = crate::plan::PlanEngine::new(
            store.clone(),
            auth.clone(),
            crate::plan::Network::Offline,
        );
        #[cfg(debug_assertions)]
        let sessions = crate::school_session::SchoolSessions::new(None, auth);
        Self {
            root,
            store,
            files,
            sync,
            #[cfg(debug_assertions)]
            sessions,
        }
    }

    fn service(&self) -> AgentService {
        AgentService::new(
            self.store.clone(),
            self.files.clone(),
            self.sync.hints(),
            self.workspaces(),
            Arc::new(Err(UNOPENED.into())),
            #[cfg(debug_assertions)]
            self.sessions.clone(),
        )
    }

    fn workspaces(&self) -> AssignmentWorkspaces {
        AssignmentWorkspaces::new(self.files.clone())
    }

    fn seed_offering(&self) {
        self.store
            .catalog_upsert_offerings(&[crate::subscriptions::tests::science("202634954")])
            .unwrap();
    }

    fn seed_calendar(&self) {
        let calendar = serde_json::from_str(include_str!(
            "../../tests/fixtures/subscriptions/data/2026/academic-calendar.json"
        ))
        .unwrap();
        self.store
            .write(None, |tx| {
                crate::subscriptions::apply_reference(tx, Some(&calendar), None)
            })
            .unwrap();
    }

    /// A row of `table` as LMS ingest stores it.
    fn seed_lms(&self, table: &str, value: &serde_json::Value) {
        self.store
            .write(None, |transaction| {
                transaction
                    .execute(
                        &format!(
                            "INSERT INTO {table} (id,value,hash,updated_at,updated_by,rev)
                             VALUES (?1,?2,'seed','2026-10-01T00:00:00Z','lms',1)"
                        ),
                        rusqlite::params![value["id"].as_str().unwrap(), value.to_string()],
                    )
                    .map_err(DataError::from)
            })
            .unwrap();
    }

    /// Applies a workspace intent the way the app does.
    fn intent(&self, intent: crate::workspace::WorkspaceIntent) {
        let service = crate::workspace::WorkspaceService::new(self.store.clone());
        service.commit(intent).unwrap();
    }
}

/// 2026-10-19, a Monday of 3Q, 09:30 in Japan.
fn monday_morning() -> chrono::DateTime<chrono::Utc> {
    "2026-10-19T00:30:00Z".parse().unwrap()
}

#[test]
fn trace_keeps_validation_write_and_read_shape_together() {
    let fixture = Fixture::new();
    let service = fixture.service();
    let created = service
        .call(
            "weekly_event_create",
            json!({"term":"2026-3Q","title":"Review","days":[1],"startTime":"09:00","endTime":"09:45"}))
        .unwrap();
    let id = created["id"].as_str().unwrap();
    assert!(created.get("rev").is_none());

    let updated = service
        .call(
            "weekly_event_update",
            json!({"id":id,"room":"W9","endTime":"10:00"}),
        )
        .unwrap();
    assert_eq!(updated, json!({"id":id}));
    let templates = service
        .call("courses", json!({"year":2026,"quarter":"3Q"}))
        .unwrap();
    assert_eq!(templates["events"][0]["room"], "W9");
    assert_eq!(templates["events"][0]["endTime"], "10:00");
    assert!(templates["events"][0].get("rev").is_none());
}

#[test]
fn weekly_event_tools_meet_the_editor_rules_and_invalid_writes_do_not_commit() {
    let fixture = Fixture::new();
    let service = fixture.service();
    let lab = service
        .call(
            "weekly_event_create",
            json!({"term":"2026-3Q","title":"Lab","days":[2],"startTime":"13:30","endTime":"15:10"}))
        .unwrap();
    let before = fixture.store.user_rows("personal_events").unwrap();
    for (tool, args) in [
        (
            "weekly_event_create",
            json!({"term":"2026-5Q","title":"Q","days":[1],"startTime":"09:00","endTime":"10:00"}),
        ),
        (
            "weekly_event_create",
            json!({"term":"2026-3Q","title":"Sunday+1","days":[8],"startTime":"09:00","endTime":"10:00"}),
        ),
        (
            "weekly_event_create",
            json!({"term":"2026-3Q","title":"No days","startTime":"09:00","endTime":"10:00"}),
        ),
        (
            "weekly_event_update",
            json!({"id":lab["id"],"endTime":"12:00"}),
        ),
        (
            "weekly_event_update",
            json!({"id":"missing","title":"Ghost"}),
        ),
    ] {
        let error = service.call(tool, args.clone()).unwrap_err();
        assert!(matches!(error, AgentError::InvalidInput(_)), "{args}");
        assert_eq!(fixture.store.user_rows("personal_events").unwrap(), before);
    }

    // Writers that bypass the shared save meet the same contract.
    let error = fixture
        .store
        .agent_write(&[], |write, _| {
            write.put(
                "personal_events",
                json!({"kind":"event","termId":"2026-3Q","title":"Raw","room":"","days":[],"startTime":"09:00","endTime":"10:00"}),
                None,
            )
        })
        .unwrap_err();
    assert!(matches!(
        error,
        AgentWriteError::Data(DataError::InvalidInput(_))
    ));

    service
        .call("weekly_event_delete", json!({"id":lab["id"]}))
        .unwrap();
    let error = service
        .call("weekly_event_delete", json!({"id":lab["id"]}))
        .unwrap_err();
    assert!(matches!(error, AgentError::InvalidInput(_)));
}

// Access off refuses reads and writes alike before anything is written;
// unknown tools and unknown arguments are refused by the contract itself.
#[test]
fn closed_access_and_unknown_calls_fail_before_mutation() {
    let fixture = Fixture::new();
    let service = fixture.service();
    assert!(matches!(
        service.call("submit_everything", json!({})),
        Err(AgentError::UnknownTool)
    ));
    let error = service
        .call(
            "weekly_event_create",
            json!({"term":"2026-3Q","title":"Extra","days":[1],"startTime":"09:00","endTime":"09:30","colour":"red"}),
        )
        .unwrap_err();
    assert!(matches!(error, AgentError::InvalidInput(_)), "{error}");
    assert!(fixture
        .store
        .user_rows("personal_events")
        .unwrap()
        .is_empty());

    agent_access(&fixture.store, false);
    assert!(matches!(
        service.call("grades", json!({})),
        Err(AgentError::Disabled)
    ));
    assert!(matches!(
        service.call(
            "weekly_event_create",
            json!({"term":"2026-3Q","title":"No","days":[1],"startTime":"09:00","endTime":"09:30"}),
        ),
        Err(AgentError::Disabled)
    ));
    assert!(fixture
        .store
        .user_rows("personal_events")
        .unwrap()
        .is_empty());
}

// What `tools/list` serves: every input and answer is a self-contained
// object schema (structured results must be objects), arguments outside the
// schema are refused, and the side effect decides the hints.
#[test]
fn every_tool_declares_object_schemas_and_its_effect() {
    for tool in tools() {
        for schema in [&tool.input_schema, &tool.output_schema] {
            assert_eq!(schema.get("type"), Some(&json!("object")), "{}", tool.name);
            assert!(!schema.contains_key("$defs"), "{}", tool.name);
        }
        assert_eq!(
            tool.input_schema.get("additionalProperties"),
            Some(&json!(false)),
            "{}",
            tool.name
        );
        if tool.effect == Effect::Read {
            assert!(tool.idempotent && !tool.destructive, "{}", tool.name);
        }
        // Whatever a client's approval mode, a call that can change the
        // school (an LMS write, a dev build's school_send) asks the person.
        let asks = tool.meta.get("anthropic/requiresUserInteraction") == Some(&json!(true));
        let changes_school = !matches!(tool.effect, Effect::Read | Effect::LocalWrite);
        assert_eq!(asks, changes_school, "{}", tool.name);
        if asks {
            assert!(
                tool.destructive && tool.open_world && !tool.read_only,
                "{}",
                tool.name
            );
        }
    }
    let lms_writes = tools()
        .iter()
        .filter(|tool| tool.effect == Effect::LmsWrite)
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(lms_writes, ["submission_save", "submission_remove"]);
    let names = tools()
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len());
}

// An LMS write tool needs its own switch on top of agent access, checked
// before its arguments are even read; when the submission service could
// not open, the tools answer `unavailable` with the reason it gave.
#[test]
fn lms_write_tools_need_their_own_switch() {
    use crate::error_code::{Coded, ErrorCode};
    let fixture = Fixture::new();
    let service = fixture.service();
    let refused = service
        .call("submission_save", json!({"preparationId": "p"}))
        .unwrap_err();
    assert_eq!(refused.code(), ErrorCode::LmsWritesDisabled);
    let detached = service
        .call("submission_status", json!({"operationId": "o"}))
        .unwrap_err();
    assert_eq!(detached.code(), ErrorCode::Unavailable);
    assert!(detached.to_string().ends_with(UNOPENED), "{detached}");
}

// The dev school tools (`approach/mcp-dev-school-fetch`) reach only the
// LMS and 教務Web, never set a credential header, keep sign-in, logout and
// LMS token pages out of reach however the path is spelled (the LMS lives
// under a yearly prefix), write files only into their own folder, split
// reads from other methods, and never show a Location that carries an app
// launch's token. All of it is refused before any request.
#[cfg(debug_assertions)]
#[test]
fn school_tools_keep_credentials_and_sign_in_out_of_reach() {
    use crate::error_code::{Coded, ErrorCode};
    let fixture = Fixture::new();
    let service = fixture.service();
    let lms = |path: &str| format!("https://lms.s.isct.ac.jp{path}");
    for (tool, args) in [
        (
            "school_fetch",
            json!({"site": "lms", "url": "https://isct.ex-tic.com/auth/session"}),
        ),
        (
            "school_fetch",
            json!({"site": "kyomu", "url": lms("/2025/my/")}),
        ),
        (
            "school_fetch",
            json!({"site": "lms", "url": "http://lms.s.isct.ac.jp/2025/my/"}),
        ),
        (
            "school_fetch",
            json!({"site": "lms", "url": lms("/2025/my/"), "headers": {"Cookie": "MoodleSession=x"}}),
        ),
        (
            "school_fetch",
            json!({"site": "lms", "url": lms("/2025/my/"), "headers": {"authorization": "Bearer x"}}),
        ),
        (
            "school_fetch",
            json!({"site": "lms", "url": lms("/2025/user/managetoken.php")}),
        ),
        (
            "school_fetch",
            json!({"site": "lms", "url": lms("/2025//user/%6Danagetoken.php")}),
        ),
        (
            "school_fetch",
            json!({"site": "lms", "url": lms("/2025/admin/tool/mobile/launch.php?service=moodle_mobile_app")}),
        ),
        (
            "school_fetch",
            json!({"site": "lms", "url": lms("/2025/login/logout.php")}),
        ),
        (
            "school_fetch",
            json!({"site": "kyomu", "url": "https://kyomu0.gakumu.titech.ac.jp/Titech/Default.aspx"}),
        ),
        (
            "school_fetch",
            json!({"site": "lms", "url": lms("/2025/my/"), "saveAs": "../escape"}),
        ),
        (
            "school_fetch",
            json!({"site": "lms", "url": lms("/2025/my/"), "method": "POST"}),
        ),
        (
            "school_send",
            json!({"site": "lms", "url": lms("/2025/my/"), "method": "GET"}),
        ),
    ] {
        let refused = service.call(tool, args.clone()).unwrap_err();
        assert_eq!(refused.code(), ErrorCode::InvalidInput, "{args}");
    }
    // A request that passes the checks goes to Core's sessions, which
    // send nothing for an account never set up. Tools run on a blocking
    // thread of the shell's runtime, as here.
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let unset = service
        .call(
            "school_fetch",
            json!({"site": "lms", "url": lms("/2025/my/")}),
        )
        .unwrap_err();
    assert_eq!(unset.code(), ErrorCode::Unavailable, "{unset}");
    assert_eq!(
        super::school::shown_location("moodlemobile://token=c2VjcmV0".into()),
        "moodlemobile:(withheld)"
    );
    for kept in [
        "https://lms.s.isct.ac.jp/2025/my/",
        "/2025/login/index.php",
        "view.php?id=1",
    ] {
        assert_eq!(super::school::shown_location(kept.into()), kept);
    }
}

#[test]
fn transaction_rechecks_revoked_access_before_running_the_write() {
    let fixture = Fixture::new();
    agent_access(&fixture.store, false);
    let ran = std::cell::Cell::new(false);
    let result = fixture.store.agent_write(&[], |_, _| {
        ran.set(true);
        Ok(())
    });
    assert!(matches!(result, Err(AgentWriteError::Disabled)));
    assert!(!ran.get());
}

#[test]
fn concurrent_plan_add_converges_on_one_course_and_plan_item() {
    let fixture = Fixture::new();
    fixture.seed_offering();
    let service = Arc::new(fixture.service());
    let barrier = Arc::new(Barrier::new(2));
    let mut threads = Vec::new();
    for _ in 0..2 {
        let service = service.clone();
        let barrier = barrier.clone();
        threads.push(std::thread::spawn(move || {
            barrier.wait();
            service.call(
                "plan_add",
                json!({"offeringId":"202634954","term":"2026-3Q"}),
            )
        }));
    }
    let results = threads
        .into_iter()
        .map(|thread| thread.join().unwrap().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(results[0]["planItemId"], results[1]["planItemId"]);
    assert_eq!(fixture.store.user_rows("manual_courses").unwrap().len(), 1);
    assert_eq!(fixture.store.user_rows("plan_items").unwrap().len(), 1);
}

#[test]
fn schedule_and_courses_reject_reversed_ranges_and_unknown_quarters() {
    let fixture = Fixture::new();
    let service = fixture.service();
    let error = service
        .call("schedule", json!({"from":"2026-10-20","to":"2026-10-19"}))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "date range must be ordered and no longer than 366 days"
    );
    let error = service
        .call("courses", json!({"year":2026,"quarter":"5Q"}))
        .unwrap_err();
    assert!(matches!(error, AgentError::InvalidInput(_)), "{error}");
}

#[test]
fn plan_add_places_a_multi_quarter_offering_in_each_of_its_quarters() {
    let fixture = Fixture::new();
    fixture
        .store
        .catalog_upsert_offerings(&[json!({
            "id":"202612346", "year":2026, "quarters":["3Q","4Q"], "code":"ABC.201",
            "title":{"en":"Long Systems"}, "instructors":[{"en":"Ada"}],
            "instructionLanguage":"en", "format":{"kinds":["lecture"]}, "media":{},
            "credits":{"lecture":2.0,"exercise":0.0,"lab":0.0},
            "schedule":[{"kind":"weekly","day":1,"periods":[1,2],"room":{"en":"W1"}}],
            "academicUnit":{"en":"Engineering"}, "intensive":false,
            "syllabusUrl":"https://example.invalid/202612346", "fetchedAt":{}
        })])
        .unwrap();
    let service = fixture.service();
    let added = service
        .call(
            "plan_add",
            json!({"offeringId":"202612346","term":"2026-4Q"}),
        )
        .unwrap();
    assert_eq!(added["terms"], json!(["2026-3Q", "2026-4Q"]));
    let quarter_plan = |term: &str| {
        fixture
            .store
            .user_rows("plan_items")
            .unwrap()
            .into_iter()
            .find(|row| row["termId"] == term)
            .unwrap()
    };
    let other_quarter = quarter_plan("2026-4Q");
    let removed_id = quarter_plan("2026-3Q")["id"].clone();
    assert_eq!(added["planItemId"], other_quarter["id"]);
    // Older versions could delete the offline description even while another
    // matching plan survived. The draft still has a course in both quarters.
    let description = fixture.store.user_rows("manual_courses").unwrap().remove(0);
    fixture
        .store
        .delete_user_record("manual_courses", description["id"].as_str().unwrap())
        .unwrap();
    // One course, the same in each of its quarters.
    let ids: Vec<_> = ["3Q", "4Q"]
        .map(|quarter| {
            let courses = service
                .call("courses", json!({"year":2026,"quarter":quarter}))
                .unwrap();
            assert_eq!(
                courses["courses"][0]["offeringId"], "202612346",
                "{quarter}"
            );
            courses["courses"][0]["id"].clone()
        })
        .into();
    assert_eq!(ids[0], ids[1]);
    service
        .call(
            "plan_remove",
            json!({"offeringId":"202612346","term":"2026-3Q"}),
        )
        .unwrap();
    let removed = service
        .call("courses", json!({"year":2026,"quarter":"3Q"}))
        .unwrap();
    assert_eq!(removed["courses"], json!([]));
    let again = service
        .call(
            "plan_add",
            json!({"offeringId":"202612346","term":"2026-3Q"}),
        )
        .unwrap();
    assert_eq!(again["courseId"], ids[0]);
    assert_eq!(again["planItemId"], removed_id);
    assert_eq!(quarter_plan("2026-4Q"), other_quarter);
    let courses = service
        .call("courses", json!({"year":2026,"quarter":"3Q"}))
        .unwrap();
    assert_eq!(courses["courses"][0]["id"], ids[0]);
}

// A read tool loads only the fields its declared changes name. A field it
// uses but does not declare would read as missing and silently empty its
// answer, so each read tool must answer exactly as it does over every field.
#[test]
fn read_tools_answer_the_same_from_their_own_fields_as_from_every_field() {
    let fixture = Fixture::new();
    seed_personal_schedule(&fixture);
    let service = fixture.service();
    service
        .call(
            "weekly_event_create",
            json!({"term":"2026-3Q","title":"Review","days":[1],"startTime":"09:00","endTime":"09:45"}))
        .unwrap();
    let courses = service
        .call("courses", json!({"year":2026,"quarter":"3Q"}))
        .unwrap();
    let course = courses["courses"][0]["id"].as_str().unwrap().to_string();
    service
        .call(
            "save_intensive_schedule",
            json!({"courseId": course, "draft": {"from":"2026-10-20","to":"2026-10-21","periods":[1,2],
                "days":[{"date":"2026-10-20","periods":[1,2]}]}}),
        )
        .unwrap();
    // LMS ingest stores `folderFiles: null` for an item that is not a folder.
    let item = json!({
        "id":"lms-item:1", "kind":"material", "courseId":course, "session":0,
        "title":"Announcements", "type":"link", "module":"forum",
        "folderFiles":null, "resourceUrl":null,
        "visible":true, "source":{"provider":"lms"}
    });
    fixture.seed_lms("lms_items", &item);
    let detail = service.call("course", json!({"id": course})).unwrap();
    assert_eq!(detail["lmsItems"][0]["id"], item["id"]);
    assert!(detail["lmsItems"][0].get("folderFiles").is_none());
    assert_eq!(detail["intensive"]["days"][0]["date"], "2026-10-20");
    let every = || -> Result<View, AgentError> { Ok(fixture.store.load_reads()?) };
    for (name, args) in [
        ("today", json!({})),
        ("schedule", json!({"from":"2026-10-19","to":"2026-12-10"})),
        ("exams", json!({"year":2026,"quarter":"3Q"})),
        ("courses", json!({"year":2026,"quarter":"3Q"})),
        ("course", json!({"id": course})),
        ("course_content", json!({"courseId": course})),
        ("lecture_search", json!({"query": "MEC"})),
        ("academic_year", json!({"year": 2026})),
        ("recommended", json!({"departmentId":"math"})),
    ] {
        let tool = registry::find(name).unwrap();
        let answer = |view: &dyn Fn() -> Result<View, AgentError>| {
            let workspaces = fixture.workspaces();
            let cx = Context {
                store: &fixture.store,
                files: &fixture.files,
                sync: &fixture.sync.hints(),
                workspaces: &workspaces,
                submissions: Err(UNOPENED),
                view,
                now: jst(monday_morning()).unwrap(),
                #[cfg(debug_assertions)]
                sessions: &fixture.sessions,
            };
            tool.run(&cx, args.clone()).unwrap()
        };
        assert_eq!(
            answer(&|| load_view(&fixture.store, tool.reads)),
            answer(&every),
            "{name}"
        );
    }
    assert!(!courses["courses"].as_array().unwrap().is_empty());
}

// An agent reads an assignment, has Core create its workspace once and sees
// what it wrote into `submit/`; Core's next operation follows a newly
// selected storage root.
#[test]
fn workspace_tools_create_once_report_submit_files_and_follow_the_root() {
    let fixture = Fixture::new();
    fixture.seed_offering();
    let service = fixture.service();
    let added = service
        .call(
            "plan_add",
            json!({"offeringId":"202634954","term":"2026-3Q"}),
        )
        .unwrap();
    let assignment = json!({
        "id":"lms-assign:1", "kind":"assignment", "courseId":added["courseId"],
        "title":"Report 1", "details":"Write two pages.",
        "dueAt":"2026-10-20T14:59:00Z", "source":{"provider":"lms"}
    });
    fixture.seed_lms("assignments", &assignment);
    // From its own instant a deadline is over, to agents as on the app's pages.
    fn at_the_deadline() -> chrono::DateTime<chrono::Utc> {
        "2026-10-20T14:59:00Z".parse().unwrap()
    }
    let today = fixture
        .service()
        .with_clock(at_the_deadline)
        .call("today", json!({}))
        .unwrap();
    assert_eq!(today["assignments"], json!([]));
    assert_eq!(today["overdue"][0]["id"], "lms-assign:1");
    // Missed work stays a week, as on the app's Today.
    fn past_the_week() -> chrono::DateTime<chrono::Utc> {
        "2026-10-27T15:00:00Z".parse().unwrap()
    }
    let later = fixture
        .service()
        .with_clock(past_the_week)
        .call("today", json!({}))
        .unwrap();
    assert_eq!(later["overdue"], json!([]));
    // Downloads are async; the desktop runs tools on a blocking thread.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let call = |name: &'static str| {
        let service = service.clone();
        runtime
            .block_on(async move {
                tokio::task::spawn_blocking(move || {
                    service.call(name, json!({"assignmentId":"lms-assign:1"}))
                })
                .await
            })
            .unwrap()
            .unwrap()
    };
    let read = call("assignment");
    assert!(read.get("workspace").is_none());

    let created = call("workspace_create");
    assert_eq!(created["missing"], json!([]));
    let path = PathBuf::from(created["path"].as_str().unwrap());
    assert!(path.starts_with(crate::storage::canonical(&fixture.root.join("files")).unwrap()));
    let brief = std::fs::read_to_string(path.join("ASSIGNMENT.md")).unwrap();
    assert_eq!(read["notes"], assignment["details"]);
    assert!(brief.contains(read["notes"].as_str().unwrap()), "{brief}");
    assert!(brief.contains("# Report 1"), "{brief}");
    assert!(brief.contains("- Due: 2026-10-20 23:59 JST\n"), "{brief}");
    assert_eq!(call("workspace_create")["path"], created["path"]);
    assert_eq!(call("assignment")["workspace"]["path"], created["path"]);

    std::fs::write(path.join("submit/report.pdf"), b"%PDF-1").unwrap();
    let status = call("workspace_status");
    assert_eq!(status["exists"], true);
    assert_eq!(status["files"][0]["name"], "report.pdf");
    assert_eq!(status["files"][0]["bytes"], 6);
    assert_eq!(
        status["files"][0]["sha256"],
        "21af8e71c8703196df7fe1ff901869a88fe64c07bbaa83d838efb45a52b4f303"
    );

    let elsewhere = fixture.root.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    fixture.files.choose(Some(&elsewhere)).unwrap();
    assert_eq!(call("workspace_status")["exists"], false);
}

/// Seeds one planned Monday course (08:50–10:30, WL2-201) and the person's
/// changes to it: a quiz mark on 10-19, a cancellation on 10-26, the 11-16
/// class moved into 4Q, a corrected published exam, a published exam no
/// course matches, and an override with periods Core cannot apply.
fn seed_personal_schedule(fixture: &Fixture) {
    use crate::workspace::WorkspaceIntent::{EditExam, MarkSession};
    fixture.seed_offering();
    fixture.seed_calendar();
    let planned = fixture
        .service()
        .call(
            "plan_add",
            json!({"offeringId":"202634954","term":"2026-3Q"}),
        )
        .unwrap();
    let course_id = planned["courseId"].as_str().unwrap();
    let key = |date: &str| format!("{course_id}-weekly-0-{date}");
    fixture.intent(MarkSession {
        key: key("2026-10-19"),
        mark: "quiz".into(),
    });
    fixture.intent(MarkSession {
        key: key("2026-10-26"),
        mark: "cancelled".into(),
    });
    let feed = crate::subscriptions::tests::exams(include_str!(
        "../../tests/fixtures/schedule/published-exams.json"
    ));
    fixture
        .store
        .write(None, |tx| crate::subscriptions::apply_exam_feed(tx, &feed))
        .unwrap();
    fixture.intent(crate::workspace::WorkspaceIntent::LinkExam {
        exam_key: "reference:exams:2026:undergraduate:3q:2026-3Q-undergraduate-MEC.F201-final"
            .into(),
        course_id: Some(course_id.into()),
    });
    fixture.intent(EditExam {
        exam_key: "reference:exams:2026:undergraduate:3q:2026-3Q-undergraduate-MEC.F201-final"
            .into(),
        date: None,
        start_time: None,
        end_time: None,
        room: Some("W2".into()),
        if_changed: false,
    });
    // Rows sync brings: a class moved to another date, and one the editor
    // would refuse.
    let row = |id: &str, date: &str, change: serde_json::Value| {
        let mut row = json!({"id":id,"targetKey":key(date),"targetKind":"course","hidden":false,
            "rev":1,"updatedAt":"2026-10-01T00:00:00Z","updatedBy":"sync"});
        row.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        (id.to_owned(), key(date), row.to_string())
    };
    let rows = [
        row("moved", "2026-11-16", json!({"date":"2026-12-10"})),
        row(
            "broken",
            "2026-11-09",
            json!({"periods":[5,3],"title":"Broken"}),
        ),
    ];
    fixture
        .store
        .write(None, |transaction| {
            for row in &rows {
                transaction
                    .execute(
                        "INSERT INTO schedule_overrides (id,target_key,value,hash,updated_at,updated_by,rev)
                         VALUES (?1,?2,?3,'seed','2026-10-01T00:00:00Z','sync',1)",
                        rusqlite::params![row.0, row.1, row.2],
                    )
                    .map_err(DataError::from)?;
            }
            Ok::<_, DataError>(())
        })
        .unwrap();
}

// The person's changes reach agents as they reach the app: `today` and
// `schedule` read the calendar Core draws, `exams` the unified exam list,
// and an override Core cannot apply is reported, not silently dropped.
#[test]
fn schedule_today_and_exams_carry_the_persons_changes() {
    let fixture = Fixture::new();
    seed_personal_schedule(&fixture);
    let service = fixture.service().with_clock(monday_morning);
    let schedule = service
        .call("schedule", json!({"from":"2026-10-19","to":"2026-12-10"}))
        .unwrap();
    let day = |date: &str| {
        schedule["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|day| day["date"] == date)
            .unwrap()["occurrences"]
            .as_array()
            .unwrap()
            .clone()
    };
    let quiz = &day("2026-10-19")[0];
    assert_eq!(
        (&quiz["kind"], &quiz["quiz"]),
        (&json!("exam"), &json!(true))
    );
    // Cancelled stays in `schedule` to explain the day, marked as such.
    assert_eq!(day("2026-10-26")[0]["cancelled"], true);
    // The moved class leaves its own date and lands in 4Q.
    assert!(day("2026-11-16").is_empty());
    let moved = &day("2026-12-10")[0];
    assert_eq!(
        (&moved["overridden"], &moved["termId"]),
        (&json!(true), &json!("2026-3Q"))
    );
    // The corrected published exam is on the calendar with the person's room.
    let exam = &day("2026-11-26")[0];
    assert_eq!(
        (&exam["kind"], &exam["room"]),
        (&json!("exam"), &json!("W2"))
    );
    // A record Core skipped leaves the class as scheduled and is reported.
    assert_eq!(day("2026-11-09")[0]["overridden"], json!(null));
    assert_eq!(schedule["problems"][0]["id"], "broken");
    // The exam no course matches cannot be placed on the calendar.
    assert!(day("2026-11-27").is_empty());

    let today = service.call("today", json!({})).unwrap();
    assert_eq!(today["date"], "2026-10-19");
    assert_eq!(today["classes"][0]["quiz"], true);
    assert_eq!(today["problems"][0]["id"], "broken");
    // Today counts as the app does: the cancelled class is not held.
    fn next_monday() -> chrono::DateTime<chrono::Utc> {
        "2026-10-26T00:30:00Z".parse().unwrap()
    }
    let cancelled = fixture
        .service()
        .with_clock(next_monday)
        .call("today", json!({}))
        .unwrap();
    assert_eq!(cancelled["classes"], json!([]));

    let exams = service
        .call("exams", json!({"year":2026,"quarter":"3Q"}))
        .unwrap();
    let find = |key: &str| {
        exams["exams"]
            .as_array()
            .unwrap()
            .iter()
            .find(|exam| exam["key"] == key)
            .cloned()
            .unwrap()
    };
    let corrected =
        find("reference:exams:2026:undergraduate:3q:2026-3Q-undergraduate-MEC.F201-final");
    assert_eq!(
        (
            &corrected["room"],
            &corrected["source"]["room"],
            &corrected["edited"]
        ),
        (&json!("W2"), &json!("W2-401,W2-402"), &json!(true))
    );
    // Listed although the calendar cannot place it.
    assert!(
        find("reference:exams:2026:undergraduate:3q:2026-3Q-undergraduate-CSC.T261-final")
            .get("courseId")
            .is_none()
    );
    let marked = find(quiz["key"].as_str().unwrap());
    assert_eq!(
        (&marked["kind"], &marked["origin"]),
        (&json!("quiz"), &json!("session"))
    );
}

/// Why an operation of Core's is not a tool of the MCP server.
const NOT_TOOLS: &[(&str, &[&str])] = &[
    (
        "a tool answers or does the same in an agent's own terms",
        &[
            // today, schedule, courses, course, exams, assignment
            "query.today",
            "query.today-agenda",
            "query.timetable-weeks",
            "query.planning-week",
            "query.task-view",
            "query.assignment-board",
            "query.assignment-detail",
            "query.course-detail",
            "query.lecture-list",
            "query.scheduled-courses",
            "query.workspace-overview",
            // course_content, search_catalog
            "query.class-days",
            "query.course-search",
            "courses.search",
            // plan_*, weekly_event_*, record_lesson
            "commit.add-catalog-courses",
            "commit.remove-catalog-plans",
            "commit.save-event",
            "commit.delete-event",
            "commit.set-lesson-marks",
        ],
    ),
    (
        "lays out or checks a form of the app; saving checks the same",
        &[
            "query.teaching-periods",
            "query.academic-years",
            "query.timetable-year",
            "query.deadline-display",
            "query.exam-association",
            "query.exam-courses",
            "query.intensive-days",
            "query.validate-academic-profile",
            "query.new-event-draft",
            "query.event-draft",
            "query.class-room",
            "query.course-check",
            "query.event-check",
            "query.class-groups",
            "query.quarter-ics",
        ],
    ),
    (
        "the app's own settings, profile and upkeep stay with the person",
        &[
            "query.announcements",
            "query.subscription-views",
            "query.records",
            "query.preferences",
            "query.site-style-source",
            "query.study-profile",
            "commit.set-preferences",
            "commit.update-settings",
            "commit.set-study-profile",
            "commit.edit-academic-profile",
            "commit.select-term",
            "commit.add-term",
            "commit.remove-term",
            "commit.set-subscription",
            "commit.set-scheduled-task-enabled",
            "commit.set-class-group",
            "commit.mark-timetable-reviewed",
            "commit.mark-recent-seen",
            "commit.mark-all-recent-seen",
            "commit.dismiss-announcement",
            "materials.folder",
            "backup.export",
            "reset-preview",
        ],
    ),
    ("deletes what the person wrote", &["notes.move"]),
    (
        "signing in and out is the person's own, and takes their secrets",
        &["accounts"],
    ),
];

// An operation the app gains is offered to agents or left out on purpose;
// the two lists cannot drift apart unnoticed (`approach/agent-tool-registry`).
#[test]
fn every_operation_is_a_tool_or_says_why_not() {
    let offered = |operation: &crate::operations::Operation| {
        let action = operation.action.replace('-', "_");
        let name = match operation.domain {
            "query" | "commit" => action,
            domain => format!("{domain}_{action}"),
        };
        registry::find(&name).is_some()
    };
    let left_out = |operation: &crate::operations::Operation| {
        NOT_TOOLS
            .iter()
            .flat_map(|(_, names)| *names)
            .filter(|name| **name == operation.name() || **name == operation.domain)
            .count()
    };
    let operations = crate::operations::operations();
    for operation in &operations {
        // `today` answers for agents what `query.today` does for the page.
        if operation.name() == "query.today" {
            continue;
        }
        assert_eq!(
            usize::from(offered(operation)) + left_out(operation),
            1,
            "{} must be a tool or say why not, once",
            operation.name()
        );
    }
    for name in NOT_TOOLS.iter().flat_map(|(_, names)| *names) {
        assert!(
            operations
                .iter()
                .any(|operation| operation.name() == *name || operation.domain == *name),
            "{name} is no operation"
        );
    }
}

// What an agent changes, the next read shows, found by the names the reads
// give; a draft that is misspelt, or stale, changes nothing.
#[test]
fn an_agent_changes_the_schedule_by_what_it_read() {
    let fixture = Fixture::new();
    seed_personal_schedule(&fixture);
    let service = fixture.service().with_clock(monday_morning);
    let call = |name: &str, args: Value| service.call(name, args);
    let class = |date: &str| {
        call("schedule", json!({"from": date, "to": date})).unwrap()["days"][0]["occurrences"][0]
            .clone()
    };

    let key = class("2026-11-02")["key"].clone();
    let cancel = json!({"key": key, "mark": "cancelled"});
    assert_eq!(
        call("mark_session", cancel.clone()).unwrap(),
        json!({"changed": true})
    );
    assert_eq!(class("2026-11-02")["cancelled"], true);
    assert_eq!(
        call("mark_session", cancel).unwrap(),
        json!({"changed": false})
    );
    call(
        "set_class_room",
        json!({"key": class("2026-10-05")["key"], "room": "W9-1", "scope": "once"}),
    )
    .unwrap();
    assert_eq!(class("2026-10-05")["room"], "W9-1");

    // A day of the person's own, changed and then taken back.
    let day = |label: &str| json!({"date": "2026-11-30", "type": "no-class", "label": label});
    call("save_calendar_exception", json!({"draft": day("Trip")})).unwrap();
    let exception = || {
        let year = call("academic_year", json!({"year": 2026})).unwrap();
        let day = year["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|day| day["date"] == "2026-11-30")
            .cloned();
        day
    };
    let opened = exception().unwrap()["exception"].clone();
    call(
        "save_calendar_exception",
        json!({"draft": day("Conference"), "editing": opened}),
    )
    .unwrap();
    assert_eq!(exception().unwrap()["label"], "Conference");
    let stale = call("delete_calendar_exception", json!({"exception": opened})).unwrap_err();
    assert!(matches!(stale, AgentError::Conflict(_)), "{stale}");
    call(
        "delete_calendar_exception",
        json!({"exception": exception().unwrap()["exception"]}),
    )
    .unwrap();
    assert!(exception().is_none());

    // A course of the person's own.
    let meeting = json!({"days": [5], "periods": [], "startTime": "18:00", "endTime": "19:00", "room": "Lab"});
    call(
        "save_course",
        json!({"termId": "2026-3Q", "draft": {"title": "Reading group", "meetings": [meeting]}}),
    )
    .unwrap();
    let own = || {
        let found = call("lecture_search", json!({"query": "reading group"})).unwrap();
        let courses = call("courses", json!({"year": 2026, "quarter": "3Q"})).unwrap();
        let course = courses["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|course| course["id"] == found["courses"][0]["id"])
            .cloned();
        course
    };
    let course = own().unwrap();
    let editing = json!({"id": course["id"], "version": course["editVersion"]});
    call(
        "save_course",
        json!({"termId": "2026-3Q", "draft": {"instructor": "Ada"}, "editing": editing}),
    )
    .unwrap();
    let course = own().unwrap();
    assert_eq!(
        (&course["title"], &course["instructor"]),
        (&json!("Reading group"), &json!("Ada"))
    );
    assert_eq!(course["meetings"][0]["room"], "Lab");

    for (tool, args) in [
        (
            "save_course",
            json!({"termId": "2026-3Q", "draft": {"title": "X", "teacher": "Ada"}}),
        ),
        (
            "save_calendar_exception",
            json!({"draft": {"date": "2026-12-01", "type": "day-off", "label": "X"}}),
        ),
        // Periods the timetable cannot read would leave no timetable at all.
        (
            "save_intensive_schedule",
            json!({"courseId": course["id"], "draft": {"from": "2026-10-20", "to": "2026-10-20",
                "periods": [6, 1], "days": [{"date": "2026-10-20", "periods": [6, 1]}]}}),
        ),
        (
            "save_intensive_schedule",
            json!({"courseId": course["id"], "draft": {"from": "2026-10-20", "to": "2026-10-20",
                "periods": [1, 2], "days": [{"date": "2026-10-21", "periods": [1, 2]}]}}),
        ),
        (
            "set_assignment_mark",
            json!({"assignmentId": "a", "completedAt": "2026-10-20T00:00:00Z"}),
        ),
    ] {
        let refused = call(tool, args.clone()).unwrap_err();
        assert!(
            matches!(refused, AgentError::InvalidInput(_)),
            "{args}: {refused}"
        );
    }

    agent_access(&fixture.store, false);
    assert!(matches!(
        crate::workspace::commit_for_agent(
            &fixture.store,
            crate::workspace::WorkspaceIntent::MarkAllRecentSeen
        ),
        Err(AgentWriteError::Disabled)
    ));
}

// Notes are the person's own files: an agent adds and rewrites one it names,
// and an id no note has is refused rather than made into a note.
#[test]
fn notes_are_written_to_the_lesson_they_were_read_from() {
    let fixture = Fixture::new();
    fixture.seed_offering();
    let service = fixture.service();
    let course = service
        .call(
            "plan_add",
            json!({"offeringId":"202634954","term":"2026-3Q"}),
        )
        .unwrap()["courseId"]
        .clone();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let note = |more: Value| {
        let mut args = json!({"courseId": course, "sectionId": 7});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        args
    };
    let id = service
        .call("notes_save", note(json!({"text": "# Week 1"})))
        .unwrap()["id"]
        .clone();
    service
        .call("notes_save", note(json!({"id": id, "text": "# Week one"})))
        .unwrap();
    let list = || {
        service
            .call("notes_list", json!({"courseId": course, "sectionIds": [7]}))
            .unwrap()
    };
    let listed = list();
    assert_eq!(listed["notes"].as_array().unwrap().len(), 1);
    assert_eq!(
        service.call("notes_read", note(json!({"id": id}))).unwrap()["text"],
        "# Week one"
    );
    let unknown = "0198c0de-0000-7000-8000-000000000000";
    service
        .call("notes_save", note(json!({"id": unknown, "text": "x"})))
        .unwrap_err();
    assert_eq!(list(), listed);
}

// The data's age and what holds a source reach an agent; with no account
// saved, asking for a refresh says so there instead of failing.
#[tokio::test]
async fn sync_tools_tell_what_keeps_a_source_from_being_read() {
    let fixture = Fixture::new();
    let service = fixture.service();
    assert_eq!(
        service
            .call("sync_refresh", json!({"source": "lms"}))
            .unwrap(),
        json!({"source": "lms"})
    );
    let status = service.call("sync_status", json!({})).unwrap();
    let sources = status["sources"].as_array().unwrap();
    assert!(
        sources.iter().any(|source| source["source"] == "lms"),
        "{status}"
    );
    service
        .call("sync_refresh", json!({"source": "mail"}))
        .unwrap_err();
}

// A file already in the course folder opens without the school; one that is
// not there says why it could not be fetched instead of failing the call, and
// a page is told from a file. The command line opens the same way.
#[test]
fn a_course_file_opens_from_its_folder_or_says_why_not() {
    let fixture = Fixture::new();
    fixture.seed_offering();
    let service = fixture.service();
    let course = service
        .call(
            "plan_add",
            json!({"offeringId":"202634954","term":"2026-3Q"}),
        )
        .unwrap()["courseId"]
        .as_str()
        .unwrap()
        .to_owned();
    let file = |name: &str| {
        format!("https://lms.s.isct.ac.jp/2026/pluginfile.php/7/mod_resource/content/1/{name}")
    };
    let kept = crate::course_materials::material_path(
        &fixture.files.root().unwrap(),
        &crate::course_materials::course_folder(&fixture.store, &course).unwrap(),
        &file("notes.txt").parse().unwrap(),
    )
    .unwrap();
    std::fs::write(&kept, "week one").unwrap();

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let open = |source: String| {
        service
            .call(
                "materials_open",
                json!({"courseId": course, "source": source}),
            )
            .unwrap()
    };
    let ready = open(file("notes.txt"));
    assert_eq!(
        (
            &ready["state"],
            &ready["file"]["text"],
            &ready["file"]["bytes"]
        ),
        (&json!("ready"), &json!("week one"), &json!(8))
    );
    assert_eq!(
        PathBuf::from(ready["file"]["path"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        kept.canonicalize().unwrap()
    );
    let absent = open(file("slides.pdf"));
    assert_eq!(absent["state"], "failed");
    assert!(absent["reason"].is_string(), "{absent}");
    let page = open("https://lms.s.isct.ac.jp/2026/mod/forum/view.php?id=9".into());
    assert_eq!(page["state"], "page");
    let looked = service
        .call(
            "materials_open",
            json!({"courseId": course, "source": file("slides.pdf"), "download": false}),
        )
        .unwrap();
    assert_eq!(looked, json!({"state": "missing"}));

    // A person asks for the file they name; an agent stays under their limit
    // until it says otherwise.
    let large = |arguments: &serde_json::Map<String, Value>| arguments["large"]["default"].clone();
    let tool = registry::find("materials_open").unwrap();
    assert_eq!(
        large(tool.input_schema["properties"].as_object().unwrap()),
        false
    );
    let operation = crate::operations::operations()
        .into_iter()
        .find(|operation| operation.name() == "materials.open")
        .unwrap();
    assert_eq!(large(&operation.arguments), true);
}
