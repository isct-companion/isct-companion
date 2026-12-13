use super::super::{
    planner::Inputs,
    snapshot::{self, Parts, Shown},
    AccountWait, DataState, Held, Label, SyncFailure,
};
use super::*;
use crate::{
    reference_refresh::Subscription,
    school_auth::SchoolAuthProfile,
    school_session::{SchoolSessionState, SignInPresentation},
    sync_state::{Dataset, Key, KeyState, Outcome},
};
use chrono::Duration;
use std::collections::{HashMap, HashSet};

fn now() -> DateTime<Utc> {
    "2026-10-20T03:00:00Z".parse().unwrap()
}

fn timeout() -> SyncFailure {
    SyncFailure {
        kind: "timeout".into(),
        reason: Label {
            key: "syncStatus.failure.timedOut".into(),
            args: serde_json::json!({}),
        },
        keys_failed: 1,
        retry_at: Some(now() + Duration::minutes(5)),
        retry_time: Some(crate::label_time::LabelTime::of(
            now() + Duration::minutes(5),
        )),
        explanation: None,
        detail: None,
    }
}

/// Every row of the decision table, top to bottom. It starts with every
/// condition true and clears the one that matched before each next step, so
/// each row is shown to win over every row below it.
#[test]
fn every_row_of_the_table_wins_over_the_rows_below_it() {
    let failure = timeout();
    let checked = now() - Duration::hours(2);
    let changed = now() - Duration::days(3);
    let mut facts = StatusFacts {
        followed: false,
        has_year: false,
        resetting: true,
        checking: true,
        maintenance: Some("Until 18:00"),
        session: Some(SchoolSessionState::NotConfigured),
        held: Some(&Held::Offline),
        failure: Some(&failure),
        checked_at: Some(checked),
        changed_at: Some(changed),
    };
    let mut rows = Vec::new();
    let mut step = |facts: &StatusFacts<'_>| rows.push(decide(facts));
    step(&facts); // 1
    facts.followed = true;
    step(&facts); // 2
    facts.has_year = true;
    step(&facts); // 3
    facts.resetting = false;
    step(&facts); // 4
    facts.checking = false;
    step(&facts); // 5
    facts.maintenance = None;
    step(&facts); // 6
    facts.session = Some(SchoolSessionState::Refused);
    step(&facts); // 7: and offline does not hide it
    facts.session = Some(SchoolSessionState::Normal);
    step(&facts); // 8: offline over the failure it explains
    facts.held = Some(&Held::Cellular);
    step(&facts); // 9: the failure over the wait
    facts.failure = None;
    step(&facts); // 10
    facts.held = None;
    step(&facts); // 11
    facts.checked_at = None;
    step(&facts); // 12
    let states: Vec<_> = rows.iter().map(|row| row.state.clone()).collect();
    assert_eq!(
        states,
        [
            DataState::Off,
            DataState::NeedsYear,
            DataState::Resetting,
            DataState::Checking,
            DataState::Maintenance {
                note: Some("Until 18:00".into())
            },
            DataState::NotConnected,
            DataState::NeedsYou,
            DataState::Offline,
            DataState::Failed { failure: timeout() },
            DataState::Waiting {
                held: Held::Cellular
            },
            DataState::Current,
            DataState::NeverChecked,
        ]
    );
    // A row that follows nothing shows no check time; every other row
    // carries the times of the same records, so "not checked yet" never
    // stands beside a check time.
    for row in &rows[..2] {
        assert_eq!((row.checked_at, row.changed_at), (None, None));
    }
    for row in &rows[2..11] {
        assert_eq!(row.checked_at, Some(checked));
        assert_eq!(row.changed_at, Some(changed));
    }
    assert_eq!(rows[11].checked_at, None);
}

#[test]
fn the_other_ways_into_a_row() {
    let state = |facts: StatusFacts<'_>| decide(&facts).state;
    let checked = Some(now());
    // The planner's own reasons count like the shell facts.
    assert_eq!(
        state(StatusFacts {
            held: Some(&Held::Resetting),
            ..StatusFacts::default()
        }),
        DataState::Resetting
    );
    assert_eq!(
        state(StatusFacts {
            held: Some(&Held::Account {
                profile: SchoolAuthProfile::Science,
                wait: AccountWait::Person,
            }),
            session: Some(SchoolSessionState::Normal),
            ..StatusFacts::default()
        }),
        DataState::NeedsYou
    );
    assert_eq!(
        state(StatusFacts {
            session: Some(SchoolSessionState::NeedsWeb),
            ..StatusFacts::default()
        }),
        DataState::NeedsYou
    );
    // A notice without text is still maintenance.
    assert_eq!(
        state(StatusFacts {
            maintenance: Some(""),
            ..StatusFacts::default()
        }),
        DataState::Maintenance { note: None }
    );
    // Each wait the planner reports, a checked row and a never-read one alike.
    let paused_after_sign_in = Held::Account {
        profile: SchoolAuthProfile::TokyoTech,
        wait: AccountWait::paused(now()),
    };
    let host = Held::HostPaused {
        host: "lms.s.isct.ac.jp".into(),
        until: now(),
    };
    for held in [
        Held::Cellular,
        Held::PowerSaver,
        Held::Background,
        host,
        paused_after_sign_in,
    ] {
        for checked_at in [checked, None] {
            assert_eq!(
                state(StatusFacts {
                    held: Some(&held),
                    checked_at,
                    ..StatusFacts::default()
                }),
                DataState::Waiting { held: held.clone() }
            );
        }
    }
    // Cellular allowed: the planner holds nothing, the read's record decides.
    // A key waiting only for another key's data says nothing either.
    for held in [None, Some(&Held::Prerequisite)] {
        assert_eq!(
            state(StatusFacts {
                held,
                checked_at: checked,
                ..StatusFacts::default()
            }),
            DataState::Current
        );
        assert_eq!(
            state(StatusFacts {
                held,
                ..StatusFacts::default()
            }),
            DataState::NeverChecked
        );
    }
    // Signed in, with sessions that settle by themselves.
    for session in [
        SchoolSessionState::Normal,
        SchoolSessionState::SigningIn,
        SchoolSessionState::Unavailable,
    ] {
        assert_eq!(
            state(StatusFacts {
                session: Some(session),
                checked_at: checked,
                ..StatusFacts::default()
            }),
            DataState::Current
        );
    }
}

fn stored(
    dataset: Dataset,
    name: &str,
    fetched: Option<DateTime<Utc>>,
    changed: Option<DateTime<Utc>>,
    retry_at: Option<DateTime<Utc>>,
) -> (Key, KeyState) {
    (
        Key::new(dataset, name),
        KeyState {
            dataset: dataset.name().into(),
            key: name.into(),
            fetched_at: fetched,
            validator: None,
            outcome: fetched.map(|_| Outcome::Complete),
            message: None,
            failures: u32::from(retry_at.is_some()),
            next_eligible: retry_at,
            last_error: retry_at.map(|_| "timeout".into()),
            last_used: None,
            changed_at: changed,
            due_marks: Vec::new(),
        },
    )
}

/// The snapshot gives each official dataset its own row from its own key,
/// and each source one row from its keys and account.
#[test]
fn the_snapshot_decides_each_dataset_and_source() {
    let checked = now() - Duration::hours(1);
    let changed = now() - Duration::days(9);
    let retry_at = now() + Duration::minutes(10);
    let subscription = |kind, year, enabled| Subscription {
        kind,
        year,
        enabled,
    };
    let inputs = Inputs {
        states: [
            stored(
                Dataset::Reference,
                "calendar/2026",
                Some(checked),
                Some(changed),
                None,
            ),
            // Another year's file is not this year's row.
            stored(Dataset::Reference, "exams/2025", Some(checked), None, None),
            stored(
                Dataset::Reference,
                "important-dates/2026",
                Some(changed),
                Some(changed),
                Some(retry_at),
            ),
            stored(Dataset::KyomuPage, "grades", Some(checked), None, None),
        ]
        .into_iter()
        .collect(),
        subscriptions: vec![
            subscription("calendar", Some(2026), true),
            subscription("departments", None, true),
            subscription("important-dates", Some(2026), true),
            subscription("exams", Some(2026), true),
            subscription("class-schedules", Some(2026), false),
        ],
        ..Inputs::default()
    };
    let leased: HashSet<Key> = [Key::new(Dataset::Reference, "exams/2026")].into();
    let sessions: HashMap<_, _> = [
        (
            SchoolAuthProfile::TokyoTech,
            Shown {
                state: SchoolSessionState::Normal,
                presentation: SignInPresentation::new("", None, []),
                retry_at: None,
                maintenance: Some("Until 18:00".into()),
            },
        ),
        (
            SchoolAuthProfile::Science,
            Shown {
                state: SchoolSessionState::NotConfigured,
                presentation: SignInPresentation::new("", None, []),
                retry_at: None,
                maintenance: None,
            },
        ),
    ]
    .into();
    let snapshot = snapshot::build(Parts {
        generation: 0,
        resetting: false,
        batches: &[],
        leased: &leased,
        plan: &[],
        sessions: &sessions,
        inputs: &inputs,
        now: now(),
    });
    let rows: Vec<_> = snapshot
        .references
        .iter()
        .map(|row| (row.kind.as_str(), row.year, row.status.state.clone()))
        .collect();
    let failed = DataState::Failed {
        failure: SyncFailure {
            kind: "timeout".into(),
            reason: crate::plan::snapshot::failure_reason("timeout"),
            keys_failed: 1,
            retry_at: Some(retry_at),
            retry_time: Some(crate::label_time::LabelTime::of(retry_at)),
            explanation: crate::plan::snapshot::failure_explanation("timeout"),
            detail: None,
        },
    };
    assert_eq!(
        rows,
        [
            ("calendar", Some(2026), DataState::Current),
            ("departments", None, DataState::NeedsYear),
            ("important-dates", Some(2026), failed),
            ("exams", Some(2026), DataState::Checking),
            ("class-schedules", Some(2026), DataState::Off),
        ]
    );
    let calendar = &snapshot.references[0].status;
    assert_eq!(
        (calendar.checked_at, calendar.changed_at),
        (Some(checked), Some(changed))
    );
    // A failed row still shows when it last succeeded.
    assert_eq!(snapshot.references[2].status.checked_at, Some(changed));
    // A never-read file being read has no check time yet.
    assert_eq!(snapshot.references[3].status.checked_at, None);
    let source = |name: &str| {
        &snapshot
            .sources
            .iter()
            .find(|source| source.source == name)
            .unwrap()
            .status
    };
    // The official data as one: a file is being read.
    assert_eq!(source("references").state, DataState::Checking);
    assert_eq!(source("references").checked_at, Some(checked));
    assert_eq!(
        source("kyomu").state,
        DataState::Maintenance {
            note: Some("Until 18:00".into())
        }
    );
    assert_eq!(source("kyomu").checked_at, Some(checked));
    assert_eq!(source("lms").state, DataState::NotConnected);
    assert_eq!(source("lms").checked_at, None);
}

// Tapping a failure's banner opens an explanation only where the person can
// do something about it (sign-in-copy-final.md §2): the network gone, or the
// school not answering, each naming Retry. A school error, a changed site or
// storage has nothing to add to what the banner says.
#[test]
fn a_failure_explains_itself_only_when_the_person_can_act() {
    use crate::plan::{snapshot::failure_explanation, SyncExplanationAction};
    let explained = |kind: &str| failure_explanation(kind).map(|it| (it.key, it.action));
    assert_eq!(
        explained("offline"),
        Some((
            "schoolSession.problem.network".into(),
            SyncExplanationAction::Retry
        ))
    );
    for kind in ["timeout", "connect", "stalled", "host-paused"] {
        assert_eq!(
            explained(kind),
            Some((
                "schoolSession.problem.unanswered".into(),
                SyncExplanationAction::Retry
            )),
            "{kind}"
        );
    }
    for kind in [
        "http-503",
        "site-changed",
        "parse",
        "storage",
        "sign-in",
        "cancelled",
    ] {
        assert_eq!(explained(kind), None, "{kind}");
    }
}
