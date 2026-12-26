// Demo builds have no school keys (`school::planner`), so cases that
// lease them or check their ordering run in the live build only.
use super::super::{
    engine::{BackgroundWork, Duty, OpportunityEnd, Priority},
    school::{
        self,
        holds::{Credentials, Facts, Held},
        inputs::{Inputs, ReferenceWatch},
        keys::{self, Lane},
        planner::{self, Candidate},
        Gated, Hint, KeyEnd, Scope, View,
    },
    status::{
        snapshot::{self, Batch, FailedKey},
        DataState, RetryPlan, RunView, SyncAttention, SyncAttentionProblem, SyncSnapshot, SyncWork,
    },
};
#[cfg(not(feature = "demo"))]
use super::super::{
    engine::{Depth, Lease},
    school::{freshness, holds::Waited, SchoolReaders},
};
use super::PlanEngine;
#[cfg(feature = "agent")]
use super::{ReadRefused, ReadRequest};
#[cfg(not(feature = "demo"))]
use app_infra::vault::test_support::MemoryVault;
use app_infra::vault::test_support::NoVault;
use app_local::store::{
    sync_state::{self, Commit},
    DataStore,
};
use app_rules::{
    freshness::{
        failure::ReadFailure, lms::StoredLmsCourse, Dataset, Due, Key, KeyState, Outcome,
        RunOutcome,
    },
    school::site::SchoolSite,
};
use app_school::hosts::Host;
#[cfg(feature = "agent")]
use app_school::moodle::submission::TransportError;
use app_school::moodle::TokenFact;
use app_school::session::auth::{SchoolAuthProfile, SchoolAuthService};
use app_school::session::{
    AccountFacts, SchoolSessionState, SignInAdmission, SignInPresentation, Site,
};
use app_school::session::{AccountWait, Network};
#[cfg(not(feature = "demo"))]
use app_school::{
    hosts::Http,
    moodle::{MoodleClient, MoodleFunction, Via},
    session::SchoolSessions,
};
use chrono::{DateTime, Duration, Utc};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// 12:00 in Japan on a weekday of the third quarter.
fn now() -> DateTime<Utc> {
    "2026-10-20T03:00:00Z".parse().unwrap()
}

fn key(dataset: Dataset, key: &str) -> Key {
    Key::new(dataset, key)
}

fn stored(
    dataset: Dataset,
    name: &str,
    fetched: Option<DateTime<Utc>>,
    next_eligible: Option<DateTime<Utc>>,
) -> (Key, KeyState) {
    (
        key(dataset, name),
        KeyState {
            dataset: dataset.name().into(),
            key: name.into(),
            fetched_at: fetched,
            validator: None,
            outcome: fetched.map(|_| Outcome::Complete),
            message: None,
            failures: u32::from(next_eligible.is_some()),
            next_eligible,
            last_error: next_eligible.map(|_| ReadFailure::Timeout),
            last_used: None,
            changed_at: None,
            due_marks: Vec::new(),
        },
    )
}

fn course(id: u64, year: i32, quarter: u8) -> StoredLmsCourse {
    StoredLmsCourse {
        id,
        title: format!("Course {id}"),
        year: Some(year),
        quarter: Some(quarter),
        shown_in: Vec::new(),
    }
}

/// Both profiles signed in; every 教務 page read a day ago; no catalog year.
fn inputs(states: Vec<(Key, KeyState)>) -> Inputs {
    let mut all: HashMap<Key, KeyState> = keys::kyomu_keys()
        .into_iter()
        .map(|page| {
            stored(
                Dataset::KyomuPage,
                &page.key,
                Some(now() - Duration::days(1)),
                None,
            )
        })
        .collect();
    let (key, state) = stored(Dataset::Announcements, "v1", Some(now()), None);
    all.insert(key, state);
    all.extend(states);
    Inputs {
        states: all,
        courses: vec![
            course(101, 2026, 3),
            course(102, 2026, 1),
            course(103, 2025, 1),
            course(104, 2026, 3),
        ],
        science_configured: true,
        tokyo_configured: true,
        allow_cellular: false,
        references: Vec::new(),
        subscriptions: Vec::new(),
    }
}

fn facts() -> Facts {
    Facts {
        network: Network::Wifi,
        ..Facts::default()
    }
}

/// An account whose every site holds a session, its identity valid.
fn account(sites: &[Site]) -> AccountFacts {
    AccountFacts {
        admitted: true,
        identity: true,
        sign_in: SignInAdmission::Allowed,
        sites: sites.to_vec(),
    }
}

/// An account whose sessions are all gone and whose identity the school
/// found invalid: only a sign-in, as `sign_in` admits it, gets a new one.
#[cfg(not(feature = "demo"))]
fn gone(sign_in: SignInAdmission) -> AccountFacts {
    AccountFacts {
        identity: false,
        sign_in,
        ..account(&[])
    }
}

/// Both accounts signed in, the LMS token held.
fn credentials() -> Credentials {
    Credentials {
        version: 1,
        science: account(&[Site::Lms]),
        tokyo_tech: account(&[Site::Kyomu, Site::KyomuEnglish]),
        token: TokenFact::Held {
            unavailable: HashSet::new(),
        },
    }
}

fn plan(inputs: &Inputs, facts: &Facts, opens: &[View], manual: &[Key]) -> Vec<Candidate> {
    plan_with(inputs, facts, &credentials(), opens, manual)
}

fn plan_with(
    inputs: &Inputs,
    facts: &Facts,
    credentials: &Credentials,
    opens: &[View],
    manual: &[Key],
) -> Vec<Candidate> {
    let manual = manual.iter().map(|key| (key.clone(), None)).collect();
    planner::plan(
        inputs,
        facts,
        credentials,
        opens,
        &manual,
        &HashSet::new(),
        now(),
    )
}

/// Commits `key` the way a read that landed complete does.
fn complete(
    transaction: &rusqlite::Transaction<'_>,
    key: &Key,
) -> Result<(), app_local::store::DataError> {
    sync_state::commit(
        transaction,
        key,
        Commit {
            validator: None,
            outcome: Outcome::Complete,
            message: None,
        },
        app_infra::clock::now(),
    )
}

/// A run over `dataset` that has read nothing yet.
fn batch(dataset: Dataset, scope: Option<&str>, priority: Priority) -> Batch {
    Batch {
        run: "run".into(),
        group: planner::Group {
            dataset,
            scope: scope.map(str::to_owned),
            term: None,
        },
        priority,
        pending: Default::default(),
        running: Default::default(),
        done: Default::default(),
        failed: Default::default(),
        held: None,
        shown: true,
        finished_at: None,
    }
}

/// What the shells are shown with nothing leased or planned.
fn snapshot_of(
    batches: &[Batch],
    resetting: bool,
    sessions: &HashMap<SchoolAuthProfile, snapshot::Shown>,
    inputs: &Inputs,
) -> SyncSnapshot {
    snapshot::build(snapshot::Parts {
        generation: 0,
        resetting,
        batches,
        leased: &HashSet::new(),
        plan: &[],
        sessions,
        inputs,
        now: now(),
    })
}

/// The copy every shell ships, one per language.
fn catalogs() -> [serde_json::Value; 3] {
    [
        include_str!("../../../../resources/locales/en.json"),
        include_str!("../../../../resources/locales/ja.json"),
        include_str!("../../../../resources/locales/zh.json"),
    ]
    .map(|catalog| serde_json::from_str(catalog).unwrap())
}

fn find<'a>(plan: &'a [Candidate], wanted: &Key) -> Option<&'a Candidate> {
    plan.iter().find(|candidate| candidate.key == *wanted)
}

#[cfg(not(feature = "demo"))]
fn position(plan: &[Candidate], wanted: &Key) -> usize {
    plan.iter()
        .position(|candidate| candidate.key == *wanted)
        .unwrap_or_else(|| panic!("{wanted} not planned"))
}

#[cfg(not(feature = "demo"))]
#[test]
fn due_keys_are_planned_missing_first_within_each_tier() {
    let hours = |hours: i64| Some(now() - Duration::hours(hours));
    let inputs = inputs(vec![
        stored(Dataset::LmsEnrolment, "all", hours(1), None),
        stored(Dataset::LmsDeadlines, "all", hours(3), None),
        stored(Dataset::LmsAssign, "101", hours(1), None),
        stored(Dataset::LmsCourse, "102", hours(40 * 24), None),
        stored(
            Dataset::LmsAssign,
            "102",
            hours(40 * 24),
            Some(now() + Duration::minutes(10)),
        ),
        stored(Dataset::LmsCourse, "103", hours(400 * 24), None),
        // Never read: missing.
        stored(Dataset::KyomuPage, "gpa", None, None),
    ]);
    let plan = plan(&inputs, &facts(), &[], &[]);
    let at = |dataset, name| position(&plan, &key(dataset, name));

    // Current-term and 教務 keys are Visible, missing before stale.
    assert_eq!(
        find(&plan, &key(Dataset::LmsCourse, "101")).unwrap().rank,
        0
    );
    assert!(at(Dataset::LmsCourse, "101") < at(Dataset::LmsDeadlines, "all"));
    assert!(at(Dataset::KyomuPage, "gpa") < at(Dataset::LmsDeadlines, "all"));
    // A key's first read takes its full form; a stale one the light form.
    assert_eq!(
        find(&plan, &key(Dataset::LmsCourse, "101")).unwrap().depth,
        Depth::Full
    );
    assert_eq!(
        find(&plan, &key(Dataset::LmsDeadlines, "all"))
            .unwrap()
            .depth,
        Depth::Light
    );
    // Earlier terms are Background, after every Visible key; a frozen course
    // is read only when its content is missing.
    for (dataset, name) in [(Dataset::LmsCourse, "102"), (Dataset::LmsAssign, "103")] {
        let candidate = find(&plan, &key(dataset, name)).unwrap();
        assert_eq!(candidate.priority, Priority::Background);
        assert!(at(Dataset::LmsDeadlines, "all") < at(dataset, name));
    }
    assert_eq!(
        find(&plan, &key(Dataset::LmsCourse, "102"))
            .unwrap()
            .group
            .term,
        Some("past")
    );
    // Fresh, frozen and backing-off keys wait.
    for (dataset, name) in [
        (Dataset::LmsEnrolment, "all"),
        (Dataset::LmsAssign, "101"),
        (Dataset::LmsAssign, "102"),
        (Dataset::LmsCourse, "103"),
        (Dataset::KyomuPage, "grades"),
    ] {
        assert!(
            find(&plan, &key(dataset, name)).is_none(),
            "{dataset:?}/{name}"
        );
    }
    // A course whose outline was never stored is read first; its assignment
    // states wait, since they land on the rows the outline creates.
    assert_eq!(
        find(&plan, &key(Dataset::LmsCourse, "104")).unwrap().held,
        None
    );
    assert_eq!(
        find(&plan, &key(Dataset::LmsAssign, "104")).unwrap().held,
        Some(Held::Prerequisite)
    );
    // The leased key is single-flight: never planned twice.
    let leased = HashSet::from([key(Dataset::LmsCourse, "101")]);
    let again = planner::plan(
        &inputs,
        &facts(),
        &credentials(),
        &[],
        &HashMap::new(),
        &leased,
        now(),
    );
    assert!(find(&again, &key(Dataset::LmsCourse, "101")).is_none());
}

/// Every 教務 page due at once (a first read, a week gone): what the open
/// page needs is leased first, in the page's order, not by key name
/// (2026-11-22: the timetable's registrations waited behind declared, gpa,
/// grades and profile, about eleven seconds), even when declared would read
/// the list beside it (`d/cy7j2w`). A press of both reads the registered
/// list beside the declared page it vouches for, in one read, never on its
/// own (`d/cy7j2w`, `d/h8nbng`, `d/h8nbng`).
#[cfg(not(feature = "demo"))]
#[test]
fn a_visible_page_leases_its_own_keys_first_in_its_order() {
    let week_old = |page: &str| {
        stored(
            Dataset::KyomuPage,
            page,
            Some(now() - Duration::days(8)),
            None,
        )
    };
    let inputs = inputs(
        [
            "profile",
            "registrations",
            "declared",
            "grades",
            "requirements",
            "gpa",
        ]
        .into_iter()
        .map(week_old)
        .collect(),
    );
    let kyomu = |plan: &[Candidate]| -> Vec<String> {
        plan.iter()
            .filter(|candidate| candidate.lane == Lane::Kyomu)
            .map(|candidate| candidate.key.key.clone())
            .collect()
    };
    let timetable = kyomu(&plan(&inputs, &facts(), &[View::Timetable], &[]));
    assert_eq!(timetable.first().map(String::as_str), Some("registrations"));
    let grades = kyomu(&plan(&inputs, &facts(), &[View::Grades], &[]));
    assert_eq!(&grades[..3], ["grades", "gpa", "requirements"]);
    let declared = key(Dataset::KyomuPage, "declared");
    let registrations = key(Dataset::KyomuPage, "registrations");
    // Also when only declared is missing, as after a cancelled first sync.
    let mut interrupted = inputs.clone();
    interrupted.states.remove(&declared);
    for inputs in [inputs, interrupted] {
        let pressed = plan(
            &inputs,
            &facts(),
            &[],
            &[declared.clone(), registrations.clone()],
        );
        assert!(find(&pressed, &registrations).is_none());
        assert_eq!(
            find(&pressed, &declared).map(|read| (read.priority, read.depth)),
            Some((Priority::Interactive, Depth::Full))
        );
    }
}

#[cfg(not(feature = "demo"))]
#[test]
fn an_open_page_renews_after_fifteen_minutes_and_a_refresh_ignores_ttl_and_backoff() {
    let minutes = |minutes: i64| Some(now() - Duration::minutes(minutes));
    let inputs = inputs(vec![
        stored(Dataset::LmsCourse, "101", minutes(20), None),
        stored(Dataset::LmsAssign, "101", minutes(5), None),
        stored(Dataset::LmsCourse, "103", minutes(400 * 24 * 60), None),
        stored(Dataset::LmsAssign, "103", minutes(400 * 24 * 60), None),
        stored(
            Dataset::LmsCourse,
            "104",
            minutes(30),
            Some(now() + Duration::minutes(10)),
        ),
        stored(Dataset::LmsCourse, "102", minutes(60), None),
        stored(
            Dataset::LmsAssign,
            "102",
            minutes(60),
            Some(now() + Duration::minutes(10)),
        ),
        stored(Dataset::LmsEnrolment, "all", minutes(1), None),
        stored(Dataset::LmsDeadlines, "all", minutes(1), None),
    ]);
    let opens = [
        View::Course { lms_course_id: 101 },
        View::Course { lms_course_id: 103 },
        View::Course { lms_course_id: 104 },
    ];
    let plan = plan(
        &inputs,
        &facts(),
        &opens,
        &[
            key(Dataset::LmsAssign, "102"),
            key(Dataset::LmsEnrolment, "all"),
        ],
    );
    let course = find(&plan, &key(Dataset::LmsCourse, "101")).unwrap();
    assert_eq!(
        (course.priority, course.rank, course.depth),
        (Priority::Interactive, 1, Depth::Light)
    );
    assert_eq!(course.group.scope.as_deref(), Some("101"));
    // Read 5 minutes ago: within the open threshold.
    assert!(find(&plan, &key(Dataset::LmsAssign, "101")).is_none());
    // A frozen course stays frozen when opened.
    assert!(find(&plan, &key(Dataset::LmsCourse, "103")).is_none());
    // An open page's key that failed recently: shown as waiting.
    assert!(matches!(
        find(&plan, &key(Dataset::LmsCourse, "104")).unwrap().held,
        Some(Held::Backoff { .. })
    ));
    // The refresh button reads a backing-off and a fresh key now.
    for wanted in [
        key(Dataset::LmsAssign, "102"),
        key(Dataset::LmsEnrolment, "all"),
    ] {
        let candidate = find(&plan, &wanted).unwrap();
        assert_eq!(
            (candidate.priority, candidate.held.clone(), candidate.depth),
            (Priority::Interactive, None, Depth::Full)
        );
    }
}

/// The open finder reads a year's catalog it never stored (Isct-Data's
/// course files and the subject registry) at once and on any network; a
/// stored catalog, however old, stays background work, and so does the
/// catalog without the finder (`d/8j3ytx`). It reads on the Isct-Data
/// lane, with no school account.
#[test]
fn the_finder_reads_a_catalog_it_never_stored_first() {
    use app_rules::freshness::reference::{reference_key, FileScope, COURSES_KIND, SUBJECTS_KIND};
    let courses = reference_key(COURSES_KIND, FileScope::AcademicYear(2026));
    let subjects = reference_key(SUBJECTS_KIND, FileScope::Subjects);
    let watch = |key: &Key, due: Due| ReferenceWatch {
        key: key.clone(),
        due,
        stale_at: None,
    };
    let mut inputs = inputs(Vec::new());
    inputs.tokyo_configured = false;
    inputs.references = vec![
        watch(&courses, Due::Missing),
        watch(&subjects, Due::Missing),
    ];
    let finder = [View::Finder { year: 2026 }];
    let cellular = Facts {
        network: Network::Cellular,
        ..facts()
    };
    let read = |inputs: &Inputs, opens: &[View], wanted: &Key| {
        let plan = plan(inputs, &cellular, opens, &[]);
        find(&plan, wanted)
            .map(|candidate| (candidate.priority, candidate.held.clone(), candidate.lane))
    };
    for wanted in [&courses, &subjects] {
        assert_eq!(
            read(&inputs, &finder, wanted),
            Some((Priority::Interactive, None, Lane::IsctData))
        );
        assert_eq!(
            read(&inputs, &[], wanted),
            Some((Priority::Background, Some(Held::Cellular), Lane::IsctData))
        );
    }
    // The finder's run is the year's, so its progress and retry are too.
    let plan_now = plan(&inputs, &facts(), &finder, &[]);
    assert_eq!(
        find(&plan_now, &courses).unwrap().group.scope.as_deref(),
        Some("2026")
    );
    // A previewed year no followed file lists is the finder's all the same.
    let next_year = reference_key(COURSES_KIND, FileScope::AcademicYear(2027));
    let previewed = plan(&inputs, &facts(), &[View::Finder { year: 2027 }], &[]);
    let read_next = find(&previewed, &next_year).unwrap();
    assert_eq!(read_next.priority, Priority::Interactive);
    assert!(find(&plan(&inputs, &facts(), &[], &[]), &next_year).is_none());
    // A day-old catalog is renewed in the background.
    let (state_key, state) = stored(
        Dataset::Reference,
        &courses.key,
        Some(now() - Duration::days(2)),
        None,
    );
    inputs.states.insert(state_key, state);
    inputs.references[0] = watch(&courses, Due::Stale);
    assert_eq!(
        read(&inputs, &finder, &courses),
        Some((Priority::Background, Some(Held::Cellular), Lane::IsctData))
    );
}

/// After a reset the open course page asks for its course before the
/// enrolment list that course lands on exists (2026-10-25: three courses
/// failed `parse` and backed off five minutes). The course waits for the
/// list, pulls it forward, is read the moment it lands, and a course the
/// list drops while its read is in flight waits again without a failure.
#[cfg(not(feature = "demo"))]
#[tokio::test]
async fn a_course_page_opened_before_the_enrolment_list_waits_for_it() {
    let opens = [View::Course {
        lms_course_id: 12470,
    }];
    let outline = key(Dataset::LmsCourse, "12470");
    let assign = key(Dataset::LmsAssign, "12470");
    let enrolment = key(Dataset::LmsEnrolment, "all");
    // Nothing stored, not even 教務, on cellular: only the page's reads go.
    let mut empty = inputs(Vec::new());
    empty.states.clear();
    empty.courses.clear();
    let cellular = Facts {
        network: Network::Cellular,
        ..facts()
    };
    let before = plan(&empty, &cellular, &opens, &[]);
    let held = |plan: &[Candidate], wanted: &Key| {
        find(plan, wanted).map(|candidate| (candidate.priority, candidate.held.clone()))
    };
    for waiting in [&outline, &assign] {
        assert_eq!(
            held(&before, waiting),
            Some((Priority::Interactive, Some(Held::Prerequisite)))
        );
    }
    assert_eq!(
        held(&before, &enrolment),
        Some((Priority::Interactive, None))
    );
    let first = before
        .iter()
        .find(|candidate| candidate.lane == Lane::Moodle && candidate.held.is_none())
        .unwrap();
    assert_eq!(first.key, enrolment);

    // The list landed with the course: it is read now, its assignments
    // after its outline.
    let mut listed = empty.clone();
    listed
        .states
        .extend([stored(Dataset::LmsEnrolment, "all", Some(now()), None)]);
    listed.courses.push(course(12470, 2026, 3));
    let after = plan(&listed, &cellular, &opens, &[]);
    assert_eq!(held(&after, &outline), Some((Priority::Interactive, None)));
    assert_eq!(
        held(&after, &assign),
        Some((Priority::Interactive, Some(Held::Prerequisite)))
    );
    assert!(find(&after, &enrolment).is_none());
    // A list without the course: nothing can read it, so nothing waits.
    listed.courses.clear();
    assert!(find(&plan(&listed, &cellular, &opens, &[]), &outline).is_none());

    // A course the list dropped while its outline was read: no failure,
    // no backoff, and the source shows none.
    let (engine, store) = engine("not-enrolled");
    engine
        .settle_for_test(
            Lease::detached(&store, outline.clone()),
            KeyEnd::NotEnrolled {
                source: String::new(),
            },
        )
        .await;
    assert_eq!(failures(&store, &outline), 0);
    assert_eq!(
        last_run(&store),
        ("waiting".to_string(), Some("not-enrolled".to_string()))
    );
    assert!(engine.snapshot().sources[0].failure.is_none());
}

#[cfg(not(feature = "demo"))]
#[test]
fn held_reasons_follow_the_shell_facts() {
    let mut inputs = inputs(vec![stored(
        Dataset::LmsDeadlines,
        "all",
        Some(now()),
        None,
    )]);
    // 教務 grades were never read.
    inputs.states.remove(&key(Dataset::KyomuPage, "grades"));
    inputs.references = vec![ReferenceWatch {
        key: key(Dataset::Reference, "calendar/2026"),
        due: Due::Missing,
        stale_at: None,
    }];
    let deadlines = key(Dataset::LmsDeadlines, "all");
    let grades = key(Dataset::KyomuPage, "grades");
    let calendar = key(Dataset::Reference, "calendar/2026");
    // The refresh button wants the deadlines; 教務 and the calendar are
    // automatic.
    let held = |inputs: &Inputs, facts: &Facts, wanted: &Key| {
        let plan = plan(inputs, facts, &[], std::slice::from_ref(&deadlines));
        find(&plan, wanted).map(|candidate| candidate.held.clone())
    };
    let with = |change: &dyn Fn(&mut Facts)| {
        let mut facts = facts();
        change(&mut facts);
        facts
    };
    for wanted in [&deadlines, &grades, &calendar] {
        assert_eq!(held(&inputs, &facts(), wanted), Some(None));
        let offline = with(&|facts| facts.network = Network::Offline);
        assert_eq!(held(&inputs, &offline, wanted), Some(Some(Held::Offline)));
        let resetting = with(&|facts| facts.presence.resetting = true);
        assert_eq!(
            held(&inputs, &resetting, wanted),
            Some(Some(Held::Resetting))
        );
    }
    // Cellular and power saver hold background work alike, reference data
    // included; what the person asked for still runs.
    let cellular = with(&|facts| facts.network = Network::Cellular);
    assert_eq!(held(&inputs, &cellular, &deadlines), Some(None));
    assert_eq!(
        held(&inputs, &cellular, &grades),
        Some(Some(Held::Cellular))
    );
    assert_eq!(
        held(&inputs, &cellular, &calendar),
        Some(Some(Held::Cellular))
    );
    let mut allowed = inputs.clone();
    allowed.allow_cellular = true;
    assert_eq!(held(&allowed, &cellular, &calendar), Some(None));
    let saver = with(&|facts| facts.power_saver = true);
    assert_eq!(held(&inputs, &saver, &deadlines), Some(None));
    assert_eq!(
        held(&inputs, &saver, &calendar),
        Some(Some(Held::PowerSaver))
    );
    // In the background every source still reads; only a suspended app
    // holds its work.
    let background = with(&|facts| facts.presence.foreground = false);
    assert_eq!(held(&inputs, &background, &grades), Some(None));
    let suspended = with(&|facts| facts.presence.suspended = true);
    assert_eq!(
        held(&inputs, &suspended, &deadlines),
        Some(Some(Held::Background))
    );
    // A paused host holds its keys only.
    let paused = with(&|facts| {
        facts
            .paused
            .insert(Host::Kyomu.name(), now() + Duration::minutes(5));
    });
    assert!(matches!(
        held(&inputs, &paused, &grades),
        Some(Some(Held::HostPaused { host, .. })) if host == Host::Kyomu.name()
    ));
    assert_eq!(held(&inputs, &paused, &deadlines), Some(None));
    // Without saved credentials, automatic 教務 keys are not wanted.
    let mut signed_out = inputs.clone();
    signed_out.tokyo_configured = false;
    assert_eq!(held(&signed_out, &facts(), &grades), None);
}

/// Whether a due key waits is derived per key from the credentials on its
/// path and their owner's facts now, never stored per account: after the
/// school refused the password, a token or a session that still works keeps
/// its keys reading (`approach/sync-account-hold`).
#[cfg(not(feature = "demo"))]
#[test]
fn a_key_waits_only_when_no_credential_on_its_path_can_serve_it() {
    let deadlines = key(Dataset::LmsDeadlines, "all");
    let enrolment = key(Dataset::LmsEnrolment, "all");
    let grades = key(Dataset::KyomuPage, "grades");
    // Deadlines stale: a light read. The enrolment list asked for by hand:
    // its full read takes every quarter's grid from the session's dashboard.
    let mut inputs = inputs(vec![
        stored(
            Dataset::LmsDeadlines,
            "all",
            Some(now() - Duration::hours(3)),
            None,
        ),
        stored(Dataset::LmsEnrolment, "all", Some(now()), None),
    ]);
    inputs.states.remove(&grades);
    let held = |credentials: &Credentials, wanted: &Key| {
        let plan = plan_with(
            &inputs,
            &facts(),
            credentials,
            &[],
            std::slice::from_ref(&enrolment),
        );
        find(&plan, wanted).map(|candidate| candidate.held.clone())
    };
    let science = |wait| {
        Some(Some(Held::Account {
            profile: SchoolAuthProfile::Science,
            wait,
        }))
    };
    for wanted in [&deadlines, &enrolment, &grades] {
        assert_eq!(held(&credentials(), wanted), Some(None), "{wanted}");
    }

    // The saved password refused, the LMS session and identity gone, the
    // token alive: light LMS reads go on over the token; the full enrolment
    // needs the session and waits for the person. 教務 is another account.
    let refused = Credentials {
        science: gone(SignInAdmission::Person),
        ..credentials()
    };
    assert_eq!(held(&refused, &deadlines), Some(None));
    assert_eq!(held(&refused, &enrolment), science(AccountWait::Person));
    assert_eq!(held(&refused, &grades), Some(None));
    // The token confirmed absent too: nothing serves the deadlines.
    let no_token = Credentials {
        token: TokenFact::Absent { launchable: true },
        ..refused.clone()
    };
    assert_eq!(held(&no_token, &deadlines), science(AccountWait::Person));
    // Not looked for yet (a cold start, a vault read that failed): try-able.
    let unchecked = Credentials {
        token: TokenFact::Unchecked,
        ..refused.clone()
    };
    assert_eq!(held(&unchecked, &deadlines), Some(None));

    // A valid identity snapshot: the site's SSO gets a new session without
    // a password, so nothing waits.
    let silent = Credentials {
        science: AccountFacts {
            identity: true,
            ..gone(SignInAdmission::Person)
        },
        ..no_token.clone()
    };
    for wanted in [&deadlines, &enrolment] {
        assert_eq!(held(&silent, wanted), Some(None), "{wanted}");
    }

    // A pause after a sign-in without a verdict holds only the keys with no
    // usable credential, until it runs out.
    let until = now() + Duration::minutes(5);
    let paused = Credentials {
        science: gone(SignInAdmission::Paused { until }),
        ..credentials()
    };
    assert_eq!(held(&paused, &deadlines), Some(None));
    assert_eq!(
        held(&paused, &enrolment),
        science(AccountWait::Paused { until })
    );
    let over = Credentials {
        science: gone(SignInAdmission::Paused {
            until: now() - Duration::seconds(1),
        }),
        ..credentials()
    };
    assert_eq!(held(&over, &enrolment), Some(None));

    // Admission first: without saved credentials, or with a sign-out
    // pending, even a held token is not used.
    let unadmitted = Credentials {
        science: AccountFacts {
            admitted: false,
            ..account(&[Site::Lms])
        },
        ..credentials()
    };
    assert_eq!(held(&unadmitted, &deadlines), science(AccountWait::Person));
    assert_eq!(held(&unadmitted, &grades), Some(None));
}

/// A key that ended waiting is not leased again at that depth while the
/// credential facts stay at the version its wait was decided under, whatever
/// the derived rule says: its own read found what the facts do not show
/// (here the token answered the enrolment's dashboard block with no grid the
/// parser reads, and the session behind the cookie fallback was refused).
/// That record never holds another key: the deadlines use the same token and
/// go on, and so does the same key asked for in full. A pause it waited for
/// runs out on its own; a move of the facts letting it go is the engine path
/// in `a_paused_host_or_a_blocked_account_holds_keys_without_failing_them`.
#[cfg(not(feature = "demo"))]
#[test]
fn a_key_that_ended_waiting_waits_until_the_facts_move_and_holds_no_other() {
    let deadlines = key(Dataset::LmsDeadlines, "all");
    let enrolment = key(Dataset::LmsEnrolment, "all");
    let inputs = inputs(vec![
        stored(
            Dataset::LmsDeadlines,
            "all",
            Some(now() - Duration::hours(3)),
            None,
        ),
        stored(
            Dataset::LmsEnrolment,
            "all",
            Some(now() - Duration::days(2)),
            None,
        ),
    ]);
    let until = now() + Duration::minutes(1);
    let wait = |until| Held::Account {
        profile: SchoolAuthProfile::Science,
        wait: AccountWait::Paused { until },
    };
    let waited = |until| Facts {
        waited: HashMap::from([(
            (enrolment.clone(), Depth::Light),
            Waited {
                version: 1,
                held: wait(until),
            },
        )]),
        ..facts()
    };
    let held = |facts: &Facts, credentials: &Credentials, manual: &[Key], wanted: &Key| {
        let plan = plan_with(&inputs, facts, credentials, &[], manual);
        find(&plan, wanted).map(|candidate| (candidate.depth, candidate.held.clone()))
    };
    assert_eq!(
        held(&waited(until), &credentials(), &[], &enrolment),
        Some((Depth::Light, Some(wait(until))))
    );
    assert_eq!(
        held(&waited(until), &credentials(), &[], &deadlines),
        Some((Depth::Light, None))
    );
    assert_eq!(
        held(
            &waited(until),
            &credentials(),
            std::slice::from_ref(&enrolment),
            &enrolment
        ),
        Some((Depth::Full, None))
    );
    let ran_out = waited(now() - Duration::seconds(1));
    assert_eq!(
        held(&ran_out, &credentials(), &[], &enrolment),
        Some((Depth::Light, None))
    );
}

/// A REST function the token cannot serve moves only the keys that call it
/// to the session cookie (`assum/lms-token-lifetime`);
/// the token stays good for the others, and a token renewed drops the
/// evidence with the old one.
#[cfg(not(feature = "demo"))]
#[test]
fn a_function_the_token_cannot_serve_moves_only_its_keys_to_the_cookie() {
    let course = key(Dataset::LmsCourse, "101");
    let deadlines = key(Dataset::LmsDeadlines, "all");
    let token = TokenFact::Held {
        unavailable: HashSet::from([MoodleFunction::PageGetPagesByCourses]),
    };
    assert_eq!(school::via(&course, Depth::Light, &token), Via::Cookie);
    assert_eq!(school::via(&deadlines, Depth::Light, &token), Via::Token);
    // The full enrolment reads on the session whatever the token knows; a
    // token the LMS offers none of is not launched for again.
    let enrolment = key(Dataset::LmsEnrolment, "all");
    assert_eq!(
        school::via(&enrolment, Depth::Full, &TokenFact::Unchecked),
        Via::Cookie
    );
    assert_eq!(
        school::via(
            &deadlines,
            Depth::Light,
            &TokenFact::Absent { launchable: true }
        ),
        Via::Token
    );
    assert_eq!(
        school::via(
            &deadlines,
            Depth::Light,
            &TokenFact::Absent { launchable: false }
        ),
        Via::Cookie
    );
    // The session gone and unrecoverable: the course waits, the deadlines
    // read over the token.
    let inputs = inputs(vec![
        stored(
            Dataset::LmsCourse,
            "101",
            Some(now() - Duration::days(2)),
            None,
        ),
        stored(
            Dataset::LmsDeadlines,
            "all",
            Some(now() - Duration::hours(3)),
            None,
        ),
    ]);
    let refused = Credentials {
        science: gone(SignInAdmission::Person),
        token,
        ..credentials()
    };
    let plan = plan_with(&inputs, &facts(), &refused, &[], &[]);
    assert!(matches!(
        find(&plan, &course).unwrap().held,
        Some(Held::Account { .. })
    ));
    assert_eq!(find(&plan, &deadlines).unwrap().held, None);
}

fn engine(name: &str) -> (PlanEngine, DataStore) {
    engine_with(name, Arc::new(SchoolAuthService::new(NoVault)))
}

fn engine_with(name: &str, auth: Arc<SchoolAuthService>) -> (PlanEngine, DataStore) {
    let store = app_local::test_support::data(&format!("isct-sync-{name}"));
    store
        .put_workspace_setting("selectedTerm", serde_json::json!("2026-3Q"))
        .unwrap();
    let engine = PlanEngine::new(store.clone(), auth, Network::Wifi);
    (engine, store)
}

/// An engine whose Tokyo Tech account is set up, its school sessions
/// attached (they never reach the network).
#[cfg(not(feature = "demo"))]
fn tokyo_engine(name: &str, http: Option<Http>) -> (PlanEngine, DataStore, SchoolSessions) {
    let auth = Arc::new(SchoolAuthService::new(MemoryVault::default()));
    auth.promote(
        SchoolAuthProfile::TokyoTech,
        &app_school::session::auth::SchoolCredentials {
            username: "student".into(),
            password: "secret".into(),
            otp_secret: String::new(),
            matrix: "A".repeat(70),
        },
    )
    .unwrap();
    let (engine, store) = engine_with(name, auth.clone());
    let sessions = SchoolSessions::new(http, auth.clone());
    engine.attach_school(SchoolReaders {
        sessions: sessions.clone(),
        moodle: Arc::new(MoodleClient::new(auth, sessions.credential_signal())),
        kyomu_menu: Default::default(),
    });
    (engine, store, sessions)
}

fn reference_runs(snapshot: &SyncSnapshot) -> Vec<&RunView> {
    snapshot
        .runs
        .iter()
        .filter(|run| run.dataset == "reference")
        .collect()
}

#[tokio::test]
async fn runs_count_real_keys_and_a_refresh_joins_the_lease_in_flight() {
    let (engine, store) = engine("counts");
    // Every followed reference file is missing, so each is planned.
    let plan = engine.evaluate_now().await;
    let followed = plan
        .iter()
        .filter(|candidate| candidate.key.dataset == Dataset::Reference)
        .count();
    assert!(followed > 1);
    let snapshot = engine.snapshot();
    let run = reference_runs(&snapshot)[0].clone();
    assert_eq!((run.done, run.total), (0, Some(followed as u32)));

    // The independent announcement read may take the same lane first.
    let mut first = engine.lease_for_test(Lane::IsctData).unwrap();
    while first.key.dataset != Dataset::Reference {
        let id = first.run.clone();
        assert!(engine.snapshot().runs.iter().all(|run| run.run != id));
        engine
            .settle_for_test(
                first,
                KeyEnd::failed(
                    ReadFailure::Http(404),
                    crate::public::announcements::URL,
                    "HTTP 404",
                ),
            )
            .await;
        let after = engine.snapshot();
        assert!(after.attention.problem.is_none());
        assert!(after.runs.iter().all(|run| run.run != id));
        first = engine.lease_for_test(Lane::IsctData).unwrap();
    }
    assert_eq!(first.run, run.run);
    let current = engine.snapshot();
    assert!(reference_runs(&current)[0].current.is_some());
    assert!(current.sources[2].running);

    // A refresh press while the key is read joins it: not planned again.
    engine.refresh_for_test(Scope::References);
    let plan = engine.evaluate_now().await;
    assert!(plan.iter().all(|candidate| candidate.key != first.key));
    let pressed = plan
        .iter()
        .filter(|candidate| candidate.key.dataset == Dataset::Reference)
        .count();
    assert_eq!(pressed, followed - 1);

    let leased = first.key.clone();
    engine
        .settle_for_test(
            first,
            KeyEnd::failed(ReadFailure::Network, "", "unreachable"),
        )
        .await;
    let snapshot = engine.snapshot();
    let run = reference_runs(&snapshot)[0];
    assert_eq!((run.done, run.total), (0, Some(followed as u32)));
    let failure = run.failure.clone().unwrap();
    assert_eq!((failure.kind.as_str(), failure.keys_failed), ("network", 1));
    assert!(failure.retry_at.is_some());
    assert_eq!(snapshot.sources[2].failure.as_ref().unwrap().keys_failed, 1);
    // The failure backed the key off and left one run row.
    let state = store
        .write(None, |transaction| sync_state::get(transaction, &leased))
        .unwrap()
        .unwrap();
    assert_eq!(
        (state.failures, state.last_error.as_ref()),
        (1, Some(&ReadFailure::Network))
    );

    // A second press within 30 s joins the first, though the read failed.
    engine.refresh_for_test(Scope::References);
    let plan = engine.evaluate_now().await;
    assert!(plan.iter().all(|candidate| candidate.key != leased));
}

/// The plan follows what the person follows: a dataset they turned off is not
/// read and its row says so. The rows once were not loaded, so every dataset
/// was followed whatever Settings said.
#[tokio::test]
async fn the_plan_follows_the_stored_subscriptions() {
    let (engine, store) = engine("subscriptions");
    let followed = |plan: &[Candidate], kind: &str| {
        find(plan, &key(Dataset::Reference, &format!("{kind}/2026"))).is_some()
    };
    let plan = engine.evaluate_now().await;
    #[cfg(feature = "campus-map")]
    {
        use app_rules::freshness::reference::{parse_key, FileScope, Validator, PUBLIC_INDEX};
        // These keys were already persisted before the rules moved crates.
        let map = key(Dataset::Reference, "campus-map/v3");
        assert_eq!(
            parse_key(&map.key),
            Some(("campus-map".into(), FileScope::Campus))
        );
        assert!(parse_key("campus-map/v1").is_none());
        assert!(find(&plan, &map).is_some());
        assert!(find(&plan, &key(Dataset::Reference, "rooms/v1")).is_some());
        let validator = Validator {
            index_url: PUBLIC_INDEX.into(),
            index_hash: "index".into(),
            file_hash: "map".into(),
            rows: 0,
            data_url: String::new(),
        }
        .encode();
        store
            .write(None, |transaction| {
                sync_state::commit(
                    transaction,
                    &map,
                    Commit {
                        validator: Some(&validator),
                        outcome: Outcome::Complete,
                        message: None,
                    },
                    app_infra::clock::now(),
                )
            })
            .unwrap();
        assert!(find(&engine.evaluate_now().await, &map).is_none());
    }
    assert!(followed(&plan, "calendar") && followed(&plan, "exams"));
    store
        .put_user_record(
            "subscriptions",
            serde_json::json!({
                "id": "subscription:public:calendar", "kind": "calendar",
                "url": app_rules::freshness::reference::PUBLIC_INDEX, "enabled": false
            }),
        )
        .unwrap();
    let plan = engine.evaluate_now().await;
    assert!(!followed(&plan, "calendar") && followed(&plan, "exams"));
    let calendar = engine
        .snapshot()
        .references
        .into_iter()
        .find(|dataset| dataset.kind == "calendar");
    assert_eq!(calendar.unwrap().status.state, DataState::Off);
}

/// The `sync_runs` row of the last ending: outcome and error kind.
#[cfg(not(feature = "demo"))]
fn last_run(store: &DataStore) -> (String, Option<String>) {
    store
        .write(None, |transaction| {
            transaction
                .query_row(
                    "SELECT outcome, error_kind FROM sync_runs ORDER BY rowid DESC LIMIT 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(app_local::store::DataError::from)
        })
        .unwrap()
}

#[cfg(not(feature = "demo"))]
fn run_count(store: &DataStore) -> i64 {
    store
        .write(None, |transaction| {
            transaction
                .query_row("SELECT COUNT(*) FROM sync_runs", [], |row| row.get(0))
                .map_err(app_local::store::DataError::from)
        })
        .unwrap()
}

#[cfg(not(feature = "demo"))]
fn failures(store: &DataStore, key: &Key) -> u32 {
    store
        .write(None, |transaction| sync_state::get(transaction, key))
        .unwrap()
        .map_or(0, |state| state.failures)
}

/// Leaving 教務Web is a write to the school's data (`d/wdhvm1`): a read
/// leased before it never commits after it, and the confirmation read leased
/// after it does. The confirmation is one declared read with the registered
/// list beside it (`d/h8nbng`): the list is not leased on its own, and is
/// still wanted when it did not land beside the declared page.
#[cfg(not(feature = "demo"))]
#[tokio::test]
async fn leaving_kyomu_confirms_changes_after_an_earlier_refresh() {
    let (engine, store, _) = tokyo_engine("confirm-after-refresh", None);
    let registrations = key(Dataset::KyomuPage, "registrations");
    let declared = key(Dataset::KyomuPage, "declared");
    // What `school::read_kyomu_page` commits for the pages that landed.
    let land = |lease: &Lease, pages: &[&Key]| {
        if lease.key == declared && pages.contains(&&registrations) {
            lease.landed_beside();
        }
        lease.writer().write(None, |tx| {
            for page in pages {
                complete(tx, page)?;
            }
            Ok::<_, app_local::store::DataError>(())
        })
    };
    engine.refresh_for_test(Scope::Timetable);
    engine.evaluate_now().await;
    let earlier = engine.lease_for_test(Lane::Kyomu).unwrap();
    assert_eq!(earlier.key, registrations);

    // The old read started before the person finished registering online.
    engine.hints().kyomu_web_left();
    engine.evaluate_now().await;
    let write = land(&earlier, &[&registrations]);
    assert!(matches!(write, Err(Gated::Stale)), "{write:?}");
    let committed = store
        .write(None, |transaction| {
            sync_state::get(transaction, &registrations)
        })
        .unwrap();
    assert!(committed.is_none(), "the stale read committed nothing");
    engine.settle_for_test(earlier, KeyEnd::Stale).await;
    let plan = engine.evaluate_now().await;
    assert!(find(&plan, &registrations).is_none());
    assert_eq!(
        find(&plan, &declared).map(|read| read.priority),
        Some(Priority::Interactive)
    );
    let confirmation = engine.lease_for_test(Lane::Kyomu).unwrap();
    assert_eq!(confirmation.key, declared);
    land(&confirmation, &[&registrations, &declared]).unwrap();
    engine
        .settle_for_test(confirmation, KeyEnd::Done { changed: 0 })
        .await;
    let plan = engine.evaluate_now().await;
    assert!(
        find(&plan, &registrations).is_none(),
        "answered beside declared"
    );
    assert!(find(&plan, &declared).is_none());

    // A second visit can make another change inside the button's join
    // window. The registered list fails beside the declared page: the
    // declared page only adds, and the list is read again on its own.
    engine.hints().kyomu_web_left();
    engine.evaluate_now().await;
    let confirmation = engine.lease_for_test(Lane::Kyomu).unwrap();
    assert_eq!(confirmation.key, declared);
    land(&confirmation, &[&declared]).unwrap();
    engine
        .settle_for_test(confirmation, KeyEnd::Done { changed: 0 })
        .await;
    let plan = engine.evaluate_now().await;
    assert_eq!(
        find(&plan, &registrations).map(|read| read.priority),
        Some(Priority::Interactive)
    );
    assert!(find(&plan, &declared).is_none());
}

#[cfg(not(feature = "demo"))]
#[tokio::test]
async fn a_paused_host_or_a_blocked_account_holds_keys_without_failing_them() {
    let http = Http::new().unwrap();
    let (engine, store, _) = tokyo_engine("paused", Some(http.clone()));
    let page = key(Dataset::KyomuPage, "grades");
    http.report_maintenance(Host::Kyomu);
    let until = DateTime::from_timestamp(http.paused_until(Host::Kyomu).unwrap(), 0).unwrap();
    engine
        .settle_for_test(
            Lease::detached(&store, page.clone()),
            KeyEnd::HostPaused {
                host: Host::Kyomu.name(),
                until,
                source: String::new(),
            },
        )
        .await;
    let plan = engine.evaluate_now().await;
    let candidate = find(&plan, &page).unwrap();
    assert_eq!(
        candidate.held,
        Some(Held::HostPaused {
            host: Host::Kyomu.name().into(),
            until
        })
    );
    assert_eq!(failures(&store, &page), 0);
    // Not the key's failure, and no run row either (`d/kt8ts2`).
    assert_eq!(run_count(&store), 0);

    // Report network facts outside the runtime so the real hint handler
    // updates the breaker and planner without launching school HTTP reads.
    let report = |hint| {
        std::thread::scope(|threads| threads.spawn(|| engine.hint(hint)).join().unwrap());
    };
    report(Hint::Network {
        network: Network::Offline,
    });
    let plan = engine.evaluate_now().await;
    assert_eq!(find(&plan, &page).unwrap().held, Some(Held::Offline));
    assert!(engine.lease_for_test(Lane::Kyomu).is_none());
    assert!(http.paused_until(Host::Kyomu).is_some());
    report(Hint::Suspend);
    report(Hint::Network {
        network: Network::Wifi,
    });
    let plan = engine.evaluate_now().await;
    assert_eq!(find(&plan, &page).unwrap().held, Some(Held::Background));
    assert!(http.paused_until(Host::Kyomu).is_none());
    assert!(engine.lease_for_test(Lane::Kyomu).is_none());
    report(Hint::Resume);
    let plan = engine.evaluate_now().await;
    assert_eq!(find(&plan, &page).unwrap().held, None);
    assert!(engine.lease_for_test(Lane::Kyomu).is_some());
    assert_eq!(run_count(&store), 0);

    // A read that ended waiting (its sign-in was refused) is no failure of
    // the key, and no key of its path is leased again while the account's
    // credential facts stay as they were; any move of them (a Connect, a
    // Retry, a session got) lets them go at once.
    let (engine, store, sessions) = tokyo_engine("blocked", None);
    let signal = sessions.credential_signal();
    let refused_at = |version: u64| KeyEnd::Blocked {
        profile: SchoolAuthProfile::TokyoTech,
        wait: AccountWait::Person,
        version,
        source: String::new(),
    };
    let held_by_person = |plan: &[Candidate], wanted: &Key| {
        find(plan, wanted).unwrap().held
            == Some(Held::Account {
                profile: SchoolAuthProfile::TokyoTech,
                wait: AccountWait::Person,
            })
    };
    engine.evaluate_now().await;
    let lease = engine.lease_for_test(Lane::Kyomu).unwrap();
    let refused = lease.key.clone();
    engine
        .settle_for_test(lease, refused_at(signal.version()))
        .await;
    assert_eq!(failures(&store, &refused), 0);
    assert_eq!(last_run(&store).1.as_deref(), Some("sign-in"));
    let plan = engine.evaluate_now().await;
    assert!(held_by_person(&plan, &refused));
    // Its siblings wait only by the facts, which say a session can be had.
    assert!(plan
        .iter()
        .any(|candidate| candidate.key != refused && candidate.held.is_none()));
    signal.changed();
    assert!(!held_by_person(&engine.evaluate_now().await, &refused));

    // Decided before a Connect moved the facts, settled after it: stale,
    // so only its run is kept and the key goes on.
    let lease = engine.lease_for_test(Lane::Kyomu).unwrap();
    let late = lease.key.clone();
    let decided = signal.version();
    signal.changed();
    engine.settle_for_test(lease, refused_at(decided)).await;
    assert_eq!(last_run(&store).1.as_deref(), Some("sign-in"));
    assert!(!held_by_person(&engine.evaluate_now().await, &late));

    // A sign-in that found the shell offline sent nothing: no failure, and
    // the refresh button's press stays for when the network is back.
    engine.refresh_for_test(Scope::Site {
        site: SchoolSite::Kyomu,
    });
    engine.evaluate_now().await;
    let offline = engine.lease_for_test(Lane::Kyomu).unwrap();
    let pressed = offline.key.clone();
    engine
        .settle_for_test(
            offline,
            KeyEnd::Offline {
                source: String::new(),
            },
        )
        .await;
    assert_eq!(failures(&store, &pressed), 0);
    assert_eq!(
        last_run(&store),
        ("waiting".to_string(), Some("offline".to_string()))
    );
    let plan = engine.evaluate_now().await;
    let again = find(&plan, &pressed).unwrap();
    assert_eq!(
        (again.priority, again.held.clone()),
        (Priority::Interactive, None)
    );
}

#[tokio::test]
async fn closed_admission_refuses_leases_and_commits_of_the_old_generation() {
    let (engine, store) = engine("admission");
    engine.evaluate_now().await;
    let lease = engine.lease_for_test(Lane::IsctData).unwrap();
    let writer = lease.writer();
    assert_eq!(engine.generation(), 0);

    let admission = engine.close_admission().await;
    assert_eq!(engine.generation(), 1);
    assert!(lease.is_cancelled());
    assert!(engine.lease_for_test(Lane::IsctData).is_none());
    let plan = engine.evaluate_now().await;
    assert!(plan
        .iter()
        .all(|candidate| candidate.held == Some(Held::Resetting)));
    assert!(engine.snapshot().resetting);

    // The old lease's commit is refused inside the gate and writes nothing.
    let refused = writer.write(None, |transaction| complete(transaction, &lease.key));
    assert!(matches!(refused, Err(Gated::Stale)));
    assert!(lease
        .ending(&KeyEnd::failed(ReadFailure::Network, "", "unreachable"))
        .write()
        .is_none());
    assert!(store.freshness(None).unwrap().is_empty());
    assert!(engine.wait_idle(std::time::Duration::from_millis(10)).await);

    drop(admission);
    assert!(!engine.snapshot().resetting);
    engine.evaluate_now().await;
    let fresh = engine.lease_for_test(Lane::IsctData).unwrap();
    assert!(fresh
        .writer()
        .write(None, |transaction| complete(transaction, &fresh.key))
        .is_ok());
}

/// A read that runs out of time and is cancelled while it commits still ends
/// as the one thing that happened: it landed. One whose work fails leaves
/// nothing, and a cancel outside a commit cuts at once.
#[cfg(not(feature = "demo"))]
#[tokio::test]
async fn a_read_ends_as_what_its_commit_did_whatever_stops_it_meanwhile() {
    use super::super::school::{CommitTo, Landed, Unlanded};
    use app_local::store::DataError;
    let store = app_local::test_support::data("isct-sync-landing");
    let pause = || std::thread::sleep(std::time::Duration::from_millis(60));
    let lease = Lease::alone(
        store.clone(),
        Key::new(Dataset::Reference, "calendar/2026"),
        std::time::Duration::from_millis(30),
    );
    let cancel = lease.cancel.clone();
    let landing = lease.land(CommitTo::Workspace(None), move |transaction, run| {
        pause();
        cancel.cancel();
        pause();
        complete(transaction, &run.key)?;
        Ok::<_, DataError>(Landed {
            outcome: RunOutcome::Complete,
            changed: 1,
            source: "test".into(),
        })
    });
    let changed = lease.bounded(landing).await.unwrap().unwrap();
    lease.ending(&KeyEnd::Done { changed }).write();
    assert_eq!(changed, 1);
    assert_eq!(last_run(&store), ("complete".into(), None));
    assert_eq!((run_count(&store), failures(&store, &lease.key)), (1, 0));

    let other = Lease::detached(&store, Key::new(Dataset::Reference, "calendar/2025"));
    let refused = other
        .land(CommitTo::Workspace(None), |transaction, run| {
            complete(transaction, &run.key)?;
            Err::<Landed, _>(DataError::storage("refused"))
        })
        .await;
    assert!(matches!(refused, Err(Unlanded::Failed(_))));
    assert_eq!(run_count(&store), 1);
    assert_eq!(store.catalog_key_states(&[other.key]).unwrap(), [None]);

    assert!(matches!(
        lease.bounded(std::future::pending::<()>()).await,
        Err(crate::engine::Cut::Cancelled)
    ));
}

#[tokio::test]
async fn wait_idle_waits_for_a_commit_in_progress() {
    let (engine, _store) = engine("idle");
    engine.evaluate_now().await;
    let lease = engine.lease_for_test(Lane::IsctData).unwrap();
    let writer = lease.writer();
    let committing = writer.enter().unwrap();
    let _admission = engine.close_admission().await;
    // A commit that entered before the bump finishes; the reset waits.
    assert!(!engine.wait_idle(std::time::Duration::from_millis(30)).await);
    drop(committing);
    assert!(engine.wait_idle(std::time::Duration::from_millis(30)).await);
    // Nothing of the old generation enters afterwards.
    assert!(writer.enter().is_none());
}

#[test]
fn hints_read_the_shapes_the_desktop_sends() {
    // `apps/desktop/src/platform/sync.ts`.
    let hint: Hint = serde_json::from_value(serde_json::json!({
        "kind": "open", "view": {"kind": "course", "lmsCourseId": 12345}
    }))
    .unwrap();
    assert_eq!(
        hint,
        Hint::Open {
            view: View::Course {
                lms_course_id: 12345
            }
        }
    );
    let hint: Hint = serde_json::from_value(serde_json::json!({
        "kind": "refresh", "scope": {"kind": "course", "lmsCourseId": 12345}
    }))
    .unwrap();
    assert_eq!(
        hint,
        Hint::Refresh {
            scope: Scope::Course {
                lms_course_id: 12345
            }
        }
    );
    let hint: Hint = serde_json::from_value(
        serde_json::json!({"kind": "refresh", "scope": {"kind": "timetable"}}),
    )
    .unwrap();
    assert_eq!(
        hint,
        Hint::Refresh {
            scope: Scope::Timetable
        }
    );
}

/// The plan's own deadline includes what is not due yet: a fresh key at the
/// end of its TTL, an open page's key at its open threshold, a backoff at its
/// end and a paused host at its end.
#[cfg(not(feature = "demo"))]
#[test]
fn the_next_deadline_includes_keys_that_are_not_due_yet() {
    let deadlines = key(Dataset::LmsDeadlines, "all");
    let inputs = inputs(vec![
        stored(
            Dataset::LmsDeadlines,
            "all",
            Some(now() - Duration::minutes(10)),
            None,
        ),
        stored(
            Dataset::LmsEnrolment,
            "all",
            Some(now() - Duration::hours(1)),
            Some(now() + Duration::minutes(20)),
        ),
    ]);
    let next = |opens: &[View], facts: &Facts| {
        let plan = plan(&inputs, facts, opens, &[]);
        planner::next_due(
            &inputs,
            facts.presence.foreground,
            &plan,
            opens,
            &HashMap::new(),
            now(),
        )
    };
    // The deadlines key goes stale at its two-hour TTL; the enrolment list
    // backs off for twenty minutes, sooner.
    assert_eq!(next(&[], &facts()), Some(now() + Duration::minutes(20)));
    // An open page renews the deadlines at its open threshold.
    assert_eq!(
        next(&[View::Assignments], &facts()),
        Some(
            now() - Duration::minutes(10)
                + freshness::open_threshold(&View::Assignments, &deadlines, false)
        )
    );
    let mut paused = facts();
    paused
        .paused
        .insert(Host::Moodle.name(), now() + Duration::minutes(5));
    assert!(next(&[], &paused).unwrap() <= now() + Duration::minutes(20));
}

#[test]
fn announcements_poll_on_cellular_only_while_in_the_foreground() {
    let mut inputs = Inputs::default();
    let mut facts = Facts {
        network: Network::Cellular,
        ..Facts::default()
    };
    let announcements = app_local::store::announcements::key();
    let due = plan(&inputs, &facts, &[], &[]);
    let candidate = find(&due, &announcements).unwrap();
    assert_eq!(candidate.lane, Lane::IsctData);
    assert_eq!(candidate.priority, Priority::Visible);
    assert!(candidate.held.is_none());

    facts.presence.foreground = false;
    assert!(find(&plan(&inputs, &facts, &[], &[]), &announcements).is_none());

    let (key, state) = stored(
        Dataset::Announcements,
        &announcements.key,
        Some(now()),
        None,
    );
    inputs.states.insert(key, state);
    let next =
        |foreground| planner::next_due(&inputs, foreground, &[], &[], &HashMap::new(), now());
    let ttl =
        app_rules::freshness::ttl(&announcements, app_rules::freshness::Term::Current).unwrap();
    assert_eq!(next(true), Some(now() + ttl));
    assert_eq!(next(false), None);
}

/// A one-off read is admitted by the engine's rules: held now (offline, a
/// reset) it is refused at once with the reason, never queued behind a
/// fact. Two equal reads share one run of the work, which the engine owns.
#[cfg(feature = "agent")]
#[tokio::test]
async fn a_one_off_read_is_held_like_a_key_and_joins_its_equal() {
    let (engine, _store) = engine("read");
    let request = |key: &str| ReadRequest {
        key: key.into(),
        lane: Lane::Moodle,
        account: None,
        deadline: std::time::Duration::from_secs(5),
    };
    engine.hint(Hint::Network {
        network: Network::Offline,
    });
    let held = engine
        .read_submission(request("a"), || Box::pin(std::future::pending()))
        .await;
    assert!(matches!(held, Err(ReadRefused::Held(Held::Offline))));

    engine.hint(Hint::Network {
        network: Network::Wifi,
    });
    let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let release = Arc::new(tokio::sync::Notify::new());
    let read = |engine: PlanEngine| {
        let runs = runs.clone();
        let release = release.clone();
        async move {
            engine
                .read_submission(request("b"), move || {
                    Box::pin(async move {
                        runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        release.notified().await;
                        Err(TransportError::SignInRequired)
                    })
                })
                .await
        }
    };
    let first = tokio::spawn(read(engine.clone()));
    let second = tokio::spawn(read(engine.clone()));
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    release.notify_one();
    assert!(matches!(
        first.await.unwrap(),
        Ok(Err(TransportError::SignInRequired))
    ));
    assert!(matches!(
        second.await.unwrap(),
        Ok(Err(TransportError::SignInRequired))
    ));
    assert_eq!(runs.load(std::sync::atomic::Ordering::SeqCst), 1);

    let _admission = engine.close_admission().await;
    assert!(matches!(
        engine
            .read_submission(request("c"), || Box::pin(std::future::pending()))
            .await,
        Err(ReadRefused::Held(Held::Resetting))
    ));
}

/// A background 教務 read gives the lane to a page the person opened at its
/// next safe point, between two exchanges, and goes on once that page's
/// read ends; the pause does not count against its deadline (`d/cy7j2w`).
#[tokio::test(start_paused = true)]
#[cfg(not(feature = "demo"))]
async fn a_background_read_gives_the_lane_to_an_opened_page_at_its_safe_point() {
    use std::time::Duration as Elapsed;
    use tokio::time::{advance, timeout, Instant};

    let (engine, _, _) = tokyo_engine("yield", None);
    engine.evaluate_now().await;
    let background = engine.fill_for_test(Lane::Kyomu);
    assert_eq!(background.len(), 1);
    let background = background.into_iter().next().unwrap();
    assert_eq!(background.key, key(Dataset::KyomuPage, "declared"));
    let deadline = background.deadline();

    std::thread::scope(|threads| {
        threads
            .spawn(|| engine.hint(Hint::Open { view: View::Grades }))
            .join()
            .unwrap()
    });
    engine.evaluate_now().await;
    // The lane is full: nothing new is leased, the running read is asked.
    assert!(engine.fill_for_test(Lane::Kyomu).is_empty());
    // The background read runs under the worker's deadline and reaches its
    // safe point.
    let background = Arc::new(background);
    let paused = {
        let background = background.clone();
        tokio::spawn(async move {
            let work = async {
                background.checkpoint().await;
                KeyEnd::Done { changed: 0 }
            };
            PlanEngine::bounded_for_test(&background, work).await
        })
    };
    tokio::task::yield_now().await;
    let opened = engine.fill_for_test(Lane::Kyomu);
    assert_eq!(
        opened
            .iter()
            .map(|lease| lease.key.clone())
            .collect::<Vec<_>>(),
        [key(Dataset::KyomuPage, "grades")]
    );
    // The opened page takes longer than the paused read had left.
    let pause = deadline - Instant::now() + Elapsed::from_secs(1);
    advance(pause).await;
    assert!(!paused.is_finished(), "paused while the opened page reads");

    // The opened page's reads end, those its grades make due included; the
    // paused read then gets its slot back and finishes its work instead of
    // timing out.
    let mut opened = opened;
    while let Some(lease) = opened.pop() {
        assert_ne!(lease.key, background.key);
        opened.extend(
            engine
                .finish_for_test(lease, KeyEnd::Done { changed: 0 })
                .await,
        );
        if opened.is_empty() {
            opened = engine.fill_for_test(Lane::Kyomu);
        }
    }
    let end = timeout(Elapsed::from_secs(1), paused)
        .await
        .expect("the paused read resumes")
        .unwrap();
    assert!(matches!(end, KeyEnd::Done { .. }), "{end:?}");
    assert!(background.deadline() >= deadline + pause);
    // Not asked again: the next safe point goes straight on.
    timeout(Elapsed::from_millis(100), background.checkpoint())
        .await
        .expect("no second pause");
}

/// A mobile network window can end before the worker's deadline. It must
/// cancel that read, refuse new reads while suspended and free the slot
/// for the first foreground request, even when it asks for the same key.
#[cfg(feature = "agent")]
#[tokio::test(start_paused = true)]
async fn an_expired_background_window_frees_the_kyomu_slot_for_resume() {
    use std::time::Duration as Elapsed;
    use tokio::time::{advance, Instant};

    let (engine, _) = engine("background-slot");
    engine.prepare_background_start();
    // This scenario exercises an interactive read; automatic reference
    // downloads wait under power saver.
    engine.hint(Hint::PowerSaver { on: true });
    engine.begin_opportunity("mobile".into(), true);
    let request = || ReadRequest {
        key: "same-kyomu-read".into(),
        lane: Lane::Kyomu,
        account: None,
        deadline: app_school::session::KEY_DEADLINE,
    };
    let (started, entered) = tokio::sync::oneshot::channel();
    let worker = engine.clone();
    let running = tokio::spawn(async move {
        worker
            .read_submission(request(), || {
                Box::pin(async move {
                    started.send(()).unwrap();
                    std::future::pending().await
                })
            })
            .await
    });
    entered.await.unwrap();
    assert!(!engine.wait_quiet(Elapsed::from_secs(25)).await);
    assert!(engine.end_opportunity("mobile", OpportunityEnd::Finished));
    assert!(matches!(
        running.await.unwrap(),
        Err(ReadRefused::Cancelled)
    ));
    assert!(matches!(
        engine
            .read_submission(request(), || Box::pin(std::future::pending()))
            .await,
        Err(ReadRefused::Held(Held::Background))
    ));
    advance(Elapsed::from_secs(5)).await;
    engine.hint(Hint::Resume);
    engine.hint(Hint::Foreground);
    let resumed = Instant::now();
    let (began, at) = tokio::sync::oneshot::channel();
    let next = engine
        .read_submission(request(), move || {
            Box::pin(async move {
                began.send(Instant::now()).unwrap();
                Err(TransportError::SignInRequired)
            })
        })
        .await;
    assert!(matches!(next, Ok(Err(TransportError::SignInRequired))));
    assert_eq!(at.await.unwrap(), resumed);
    engine.shutdown().await;
}

/// A duty that is due once, counting its runs.
struct Once {
    work: BackgroundWork,
    due: std::sync::Mutex<Option<DateTime<Utc>>>,
    runs: std::sync::atomic::AtomicUsize,
}

impl Once {
    fn new(work: BackgroundWork, at: DateTime<Utc>) -> Arc<Self> {
        Arc::new(Self {
            work,
            due: std::sync::Mutex::new(Some(at)),
            runs: std::sync::atomic::AtomicUsize::new(0),
        })
    }
    fn runs(&self) -> usize {
        self.runs.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl Duty for Once {
    fn name(&self) -> &'static str {
        "once"
    }
    fn work(&self) -> BackgroundWork {
        self.work
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        *self.due.lock().unwrap()
    }
    fn run(self: Arc<Self>) -> app_infra::http::BoxFuture<'static, ()> {
        Box::pin(async move {
            *self.due.lock().unwrap() = None;
            self.runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })
    }
}

/// The engine runs a due duty without anyone polling it, once. A suspended
/// app runs only what its background opportunity allows: local work in an
/// opportunity without the network, everything in one with it; the
/// opportunity's wait for quiet ends once that work is done.
#[tokio::test]
async fn a_suspended_engine_runs_only_what_its_opportunity_allows() {
    let (engine, _store) = engine("duties");
    engine.prepare_background_start();
    // This exercises opportunity admission. Keep the real reference refresh
    // out of its quiet window by reporting an offline connection.
    engine.hint(Hint::Network {
        network: Network::Offline,
    });
    let local = Once::new(BackgroundWork::Local, DateTime::UNIX_EPOCH);
    let network = Once::new(BackgroundWork::Network, DateTime::UNIX_EPOCH);
    engine.register(local.clone());
    engine.register(network.clone());
    let later = DateTime::from_timestamp(app_infra::clock::now().timestamp() + 3600, 0).unwrap();
    engine.register(Once::new(BackgroundWork::Local, later));
    let mut directives = engine.wake_directives();
    engine.start(&tokio::runtime::Handle::current()).unwrap();
    let revision = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        directives.wait_for(|d| d.at == Some(DateTime::UNIX_EPOCH)),
    )
    .await
    .unwrap()
    .unwrap()
    .revision;
    assert!(engine.deadline_reached(revision));
    let revision = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        directives.wait_for(|d| d.at == Some(later)),
    )
    .await
    .unwrap()
    .unwrap()
    .revision;
    assert!(!engine.deadline_reached(revision));
    assert_eq!((local.runs(), network.runs()), (0, 0));

    engine.begin_opportunity("local".into(), false);
    assert!(engine.wait_quiet(std::time::Duration::from_secs(5)).await);
    assert_eq!((local.runs(), network.runs()), (1, 0));
    engine.end_opportunity("local", OpportunityEnd::Finished);

    engine.begin_opportunity("network".into(), true);
    // Android runs a local opportunity beside it; ending one leaves the
    // other's work alone.
    engine.begin_opportunity("local-2".into(), false);
    assert!(engine.wait_quiet(std::time::Duration::from_secs(5)).await);
    assert_eq!((local.runs(), network.runs()), (1, 1));
    assert!(!engine.end_opportunity("network", OpportunityEnd::Expired));
    assert!(!engine.in_front());
    assert!(!engine.end_opportunity("unknown", OpportunityEnd::Expired));
    assert!(engine.end_opportunity("local-2", OpportunityEnd::Finished));
}

// Session events can reach the status line out of order. A late event with a
// lower revision must not take the source back to what it said before.
#[tokio::test]
async fn a_late_session_event_does_not_take_a_source_back() {
    use app_school::session::{SchoolSessionSnapshot, SchoolSessionState, SchoolSessions};
    let (engine, _store) = engine("late-session-event");
    let session = |revision: u64, state: SchoolSessionState| {
        let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(NoVault)));
        let mut snapshot: SchoolSessionSnapshot = sessions.snapshot();
        snapshot.revision = revision;
        snapshot.profiles.science.state = state;
        snapshot
    };
    let shown = || {
        engine
            .snapshot()
            .sources
            .into_iter()
            .find(|source| source.source == "lms")
            .and_then(|source| source.session)
    };
    engine.observe(&session(5, SchoolSessionState::Refused));
    assert_eq!(shown(), Some(SchoolSessionState::Refused));
    engine.observe(&session(4, SchoolSessionState::SigningIn));
    assert_eq!(shown(), Some(SchoolSessionState::Refused));
    engine.observe(&session(6, SchoolSessionState::Normal));
    assert_eq!(shown(), Some(SchoolSessionState::Normal));
}

/// A person reporting a failed 教務Web read can only quote what the run's row
/// shows: which page, and what its reader or projection said. A paused host
/// stays a pause, not a failure.
#[test]
fn a_failed_kyomu_run_names_each_page_and_its_reason() {
    let page = |name: &str| Key::new(Dataset::KyomuPage, name);
    let reason = |end: KeyEnd| match end {
        KeyEnd::Failed { kind, reason, .. } => (kind, reason),
        _ => panic!("not a failure"),
    };
    let (kind, grades) = reason(school::net_end(
        app_school::hosts::NetError::Invalid("The grade page shape is unknown.".into()),
        String::new(),
    ));
    assert_eq!(kind, ReadFailure::Parse);
    let (kind, gpa) = reason(school::net_end(
        app_school::hosts::NetError::Http(500),
        String::new(),
    ));
    assert_eq!(kind, ReadFailure::Http(500));
    assert!(matches!(
        school::net_end(
            app_school::hosts::NetError::HostPaused {
                host: Host::Kyomu.name(),
                until_unix: 0
            },
            String::new()
        ),
        KeyEnd::HostPaused { .. }
    ));

    let failed = |kind: ReadFailure, reason: &str| FailedKey {
        kind,
        retry: None,
        reason: reason.into(),
    };
    let partly_failed = |dataset| Batch {
        running: [(page("profile"), None)].into_iter().collect(),
        failed: [
            (page("gpa"), failed(ReadFailure::Http(500), &gpa)),
            (page("grades"), failed(ReadFailure::Parse, &grades)),
        ]
        .into_iter()
        .collect(),
        ..batch(dataset, None, Priority::Interactive)
    };
    let run = snapshot::run_view(&partly_failed(Dataset::KyomuPage));
    let detail = run.failure.unwrap().detail.unwrap();
    for quoted in ["gpa: http-500", "grades", grades.as_str()] {
        assert!(detail.contains(quoted), "{quoted} missing from {detail:?}");
    }
    // The network's own words stay in the log.
    assert!(!detail.contains(&gpa), "{detail:?}");
    // A 教務Web page has no title; it is named by its page, never its key.
    assert_eq!(run.current.unwrap().key, "syncStatus.kyomuPage.profile");
    // Other datasets' keys are ids a person cannot read: no detail, and no
    // current item rather than the key standing in for a title.
    let run = snapshot::run_view(&partly_failed(Dataset::LmsCourse));
    assert_eq!(run.failure.unwrap().detail, None);
    assert_eq!(run.current, None);
}

#[test]
fn retry_scopes_cover_failed_keys_without_guessing_from_malformed_scopes() {
    let retry_at = Some(now() + Duration::minutes(5));
    let current = key(Dataset::Reference, "courses/2026");
    let inputs = inputs(vec![
        stored(Dataset::KyomuPage, "grades", None, retry_at),
        stored(Dataset::KyomuPage, "gpa", None, retry_at),
        stored(Dataset::LmsEnrolment, "all", None, retry_at),
        stored(Dataset::LmsDeadlines, "all", None, retry_at),
    ]);
    let snapshot = snapshot_of(&[], false, &HashMap::new(), &inputs);
    let scopes_for = |name| {
        &snapshot
            .sources
            .iter()
            .find(|source| source.source == name)
            .unwrap()
            .retry
            .as_ref()
            .unwrap()
            .scopes
    };
    assert_eq!(
        scopes_for("kyomu"),
        &[Scope::Site {
            site: SchoolSite::Kyomu,
        }]
    );
    assert_eq!(
        scopes_for("lms"),
        &[Scope::Site {
            site: SchoolSite::ScienceLms,
        }]
    );

    let run = |target: Key, scope: Option<&str>| {
        let failed = FailedKey {
            kind: ReadFailure::Timeout,
            retry: retry_at,
            reason: "deadline exceeded".into(),
        };
        snapshot::run_view(&Batch {
            failed: [(target.clone(), failed)].into_iter().collect(),
            ..batch(target.dataset, scope, Priority::Visible)
        })
        .retry
        .map(|plan| plan.scopes)
    };
    for scope in [None, Some("42")] {
        assert_eq!(
            run(key(Dataset::LmsAssign, "42"), scope),
            Some(vec![Scope::Course { lms_course_id: 42 }])
        );
    }
    assert!(run(key(Dataset::LmsCourse, "42"), Some("wrong")).is_none());
    // The finder's catalog run retries as that year's catalog, and a
    // malformed year names none.
    assert_eq!(
        run(current.clone(), Some("2026")),
        Some(vec![Scope::Catalog { year: 2026 }])
    );
    let queued: HashSet<_> = keys::scope_keys(&Scope::Catalog { year: 2026 }, &inputs, now())
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    assert!(queued.contains(&current) && queued.contains(&key(Dataset::Reference, "subjects/v1")));
    assert!(run(current, Some("26")).is_none());
    assert_eq!(
        run(Key::lms_deadlines(), None),
        Some(vec![Scope::Site {
            site: SchoolSite::ScienceLms
        }])
    );
    assert_eq!(
        run(key(Dataset::LmsHistory, "2025-08"), None),
        Some(vec![Scope::LmsHistory {
            year: 2025,
            month: 8
        }])
    );
    assert_eq!(
        run(key(Dataset::Reference, "calendar/2026"), None),
        Some(vec![Scope::References])
    );
}

/// A label no catalog has is shown as the raw key on iOS and Android.
#[test]
fn every_visible_dataset_has_its_sync_labels_in_every_catalog() {
    for catalog in catalogs() {
        for dataset in Dataset::ALL
            .into_iter()
            .filter(|dataset| keys::shows_run(*dataset))
        {
            let name = snapshot::label_name(dataset);
            assert!(catalog[format!("sync.run.{name}")].is_string(), "{name}");
            // The current item is passed as its title.
            assert!(
                catalog[format!("sync.current.{name}")]
                    .as_str()
                    .is_some_and(|copy| copy.contains("{{title}}")),
                "{name}"
            );
        }
        // Each 教務Web page has a name in the catalogs, so a page in
        // progress never shows its identifier.
        for page in app_rules::school::kyomu::PAGES.map(|page| page.kind) {
            assert!(
                catalog[format!("syncStatus.kyomuPage.{page}")].is_string(),
                "{page}"
            );
        }
    }
}

#[test]
fn attention_prioritizes_visible_work_and_account_blockers_below_reset() {
    let inputs = inputs(vec![stored(
        Dataset::KyomuPage,
        "grades",
        None,
        Some(now() + Duration::minutes(5)),
    )]);
    let batch = |run: &str, dataset, priority, held| Batch {
        run: run.into(),
        running: [(key(dataset, "all"), None)].into_iter().collect(),
        held,
        ..batch(dataset, None, priority)
    };
    let batches = [
        batch("background", Dataset::Reference, Priority::Background, None),
        batch(
            "account",
            Dataset::LmsDeadlines,
            Priority::Visible,
            Some(Held::Account {
                profile: SchoolAuthProfile::Science,
                wait: AccountWait::Person,
            }),
        ),
        batch("visible", Dataset::LmsCourse, Priority::Visible, None),
    ];
    let build = |batches: &[Batch], resetting| {
        snapshot_of(batches, resetting, &HashMap::new(), &inputs).attention
    };
    let primary = build(&batches, false);
    assert_eq!(
        primary.primary,
        Some(SyncWork::Active {
            run: "visible".into(),
        })
    );
    assert!(primary.busy);
    assert!(matches!(
        primary.problem,
        Some(SyncAttentionProblem::Account { .. })
    ));

    let primary = build(&batches[..2], false);
    assert_eq!(primary.primary, Some(SyncWork::Problem));
    assert!(!primary.busy);
    assert!(matches!(
        primary.problem,
        Some(SyncAttentionProblem::Account {
            profile: SchoolAuthProfile::Science,
            ..
        })
    ));
    assert_eq!(
        build(&batches, true),
        SyncAttention {
            primary: Some(SyncWork::Resetting),
            busy: true,
            problem: None
        }
    );
    let waiting = [batch(
        "waiting",
        Dataset::LmsCourse,
        Priority::Visible,
        Some(Held::Cellular),
    )];
    let attention = build(&waiting, false);
    assert_eq!(
        attention.primary,
        Some(SyncWork::Held {
            run: "waiting".into(),
        })
    );
    assert!(!attention.busy);
    assert!(
        matches!(attention.problem, Some(SyncAttentionProblem::SourceFailed {
            retry: Some(RetryPlan { scopes }), ..
        }) if scopes == [Scope::Site { site: SchoolSite::Kyomu }])
    );

    // The school closed the site the page failed on: the failure waits with
    // the rest, and the maintenance is what shows once nothing runs. What
    // still needs the person comes first.
    let sessions: HashMap<_, _> = [(
        SchoolAuthProfile::TokyoTech,
        snapshot::Shown {
            state: SchoolSessionState::Normal,
            presentation: SignInPresentation::for_profile(
                SchoolSessionState::Normal,
                None,
                None,
                false,
            ),
            maintenance: Some("Until 18:00".into()),
        },
    )]
    .into();
    let closed = |batches: &[Batch]| snapshot_of(batches, false, &sessions, &inputs).attention;
    let paused = [batch(
        "paused",
        Dataset::KyomuPage,
        Priority::Visible,
        Some(Held::HostPaused {
            host: Host::Kyomu.name().into(),
            until: now(),
        }),
    )];
    for batches in [&[][..], &paused] {
        let attention = closed(batches);
        assert_eq!(attention.problem, None);
        assert_eq!(
            attention.primary,
            Some(SyncWork::Maintenance {
                source: "kyomu".into()
            })
        );
    }
    assert_eq!(closed(&batches[1..2]).primary, Some(SyncWork::Problem));
}

/// A failure's reason is copy every catalog has, an HTTP status reaches it
/// as its number, and only a kind Core does not know falls back to the
/// generic reason.
#[test]
fn sync_failure_exposes_the_shared_reason_key_and_http_status() {
    let catalogs = catalogs();
    let reason = |kind: &str| {
        let mut state = stored(
            Dataset::Reference,
            "calendar/2026",
            None,
            Some(now() + Duration::minutes(5)),
        );
        state.1.last_error = Some(ReadFailure::from_stored(kind));
        let inputs = inputs(vec![state]);
        snapshot_of(&[], false, &HashMap::new(), &inputs)
            .sources
            .into_iter()
            .find(|source| source.source == "references")
            .unwrap()
            .failure
            .unwrap()
            .reason
    };
    let unknown = reason("other");
    for kind in [
        "http-302",
        "http-403",
        "http-503",
        "timeout",
        "dns",
        "stalled",
        "too-large",
        "host-paused",
        "cancelled",
        "other",
    ] {
        let shown = reason(kind);
        for catalog in &catalogs {
            assert!(catalog[&shown.key].is_string(), "{}", shown.key);
        }
        assert_eq!(
            shown.args.get("status").and_then(|status| status.as_str()),
            kind.strip_prefix("http-"),
            "{kind}"
        );
        if kind != "other" {
            assert_ne!(shown.key, unknown.key, "{kind}");
        }
    }
}
