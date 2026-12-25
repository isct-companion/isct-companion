use super::super::{
    snapshot::{self, Parts, Shown},
    Label,
};
use super::*;
use crate::school::inputs::Inputs;
use crate::support::{now, stored};
use app_rules::freshness::{reference::Subscription, Dataset, Key};
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::{SchoolSessionState, SignInPresentation};
use chrono::Duration;
use std::collections::{HashMap, HashSet};

fn timeout() -> SyncFailure {
    SyncFailure {
        kind: "timeout".into(),
        reason: Label {
            key: "syncStatus.failure.timedOut".into(),
            args: serde_json::json!({}),
        },
        keys_failed: 1,
        retry_at: Some(now() + Duration::minutes(5)),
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
    let person = Held::Account {
        profile: SchoolAuthProfile::Science,
        wait: AccountWait::Person,
    };
    // A maintenance notice still counts when its text is empty.
    for (held, session, maintenance, expected) in [
        (Some(&Held::Resetting), None, None, DataState::Resetting),
        (
            Some(&person),
            Some(SchoolSessionState::Normal),
            None,
            DataState::NeedsYou,
        ),
        (
            None,
            Some(SchoolSessionState::NeedsWeb),
            None,
            DataState::NeedsYou,
        ),
        (None, None, Some(""), DataState::Maintenance { note: None }),
    ] {
        assert_eq!(
            state(StatusFacts {
                held,
                session,
                maintenance,
                ..Default::default()
            }),
            expected,
            "{held:?} {session:?} {maintenance:?}"
        );
    }
    // Each wait the planner reports, a checked row and a never-read one alike.
    let paused_after_sign_in = Held::Account {
        profile: SchoolAuthProfile::TokyoTech,
        wait: AccountWait::Paused { until: now() },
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
        for (checked_at, expected) in [
            (checked, DataState::Current),
            (None, DataState::NeverChecked),
        ] {
            assert_eq!(
                state(StatusFacts {
                    held,
                    checked_at,
                    ..Default::default()
                }),
                expected,
                "{held:?} {checked_at:?}"
            );
        }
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
    let presentation = |state| SignInPresentation::for_profile(state, None, None, false);
    let sessions: HashMap<_, _> = [
        (
            SchoolAuthProfile::TokyoTech,
            Shown {
                state: SchoolSessionState::Normal,
                presentation: presentation(SchoolSessionState::Normal),
                maintenance: Some("Until 18:00".into()),
            },
        ),
        (
            SchoolAuthProfile::Science,
            Shown {
                state: SchoolSessionState::NotConfigured,
                presentation: presentation(SchoolSessionState::NotConfigured),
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
            retry_at: Some(retry_at),
            explanation: Some("schoolSession.problem.unanswered".into()),
            ..timeout()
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
