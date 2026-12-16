use super::*;
use crate::data::{commit_on, migrations};
use rusqlite::Connection;
use serde_json::Value;

/// One file of Isct-Data as it publishes it, by its path in that
/// repository (`subjects/v1/subjects.json`). The files are not in this
/// repository: `ISCT_DATA_DIR` names a folder laid out like Isct-Data, the
/// pinned files the `isct-data` workflow fetches, so the tests that read it
/// carry `isct_data` in their names and run only with `--ignored`.
pub(crate) fn isct_data(path: &str) -> String {
    let root = std::env::var("ISCT_DATA_DIR").unwrap_or_else(|_| {
        panic!("ISCT_DATA_DIR must name a folder laid out like Isct-Data, holding {path}")
    });
    std::fs::read_to_string(std::path::Path::new(&root).join(path))
        .unwrap_or_else(|error| panic!("cannot read {path} in ISCT_DATA_DIR ({root}): {error}"))
}

pub(crate) fn offering(raw: &str, id: &str) -> Value {
    let file: CourseFile = serde_json::from_str(raw).unwrap();
    file.offerings
        .iter()
        .find(|o| o.id == id)
        .unwrap()
        .row(2026, &file.group.id)
}

pub(crate) fn science(id: &str) -> Value {
    offering(
        include_str!("../../tests/fixtures/subscriptions/data/2026/courses.json"),
        id,
    )
}

pub(crate) fn exams(raw: &str) -> PublishedExamFeed {
    PublishedExamFeed {
        kind: ExamFeedKind::Exams,
        level: "undergraduate".into(),
        quarter: "3q".into(),
        url: "https://raw.githubusercontent.com/isct-companion/Isct-Data/main/exam/undergraduate/2026-3q.json".into(),
        feed: serde_json::from_str(raw).unwrap(),
    }
}

fn guide(year: i32) -> Departments {
    serde_json::from_str(&isct_data(&format!("departments-v2/{year}.json"))).unwrap()
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_stored_recommendations_are_namespaced_and_tagged_by_admission_cohort() {
    let calendar = serde_json::from_str(&isct_data("academic-calendar/2026.json")).unwrap();
    let departments_2025 = guide(2025);
    let departments_2026 = guide(2026);
    let mut connection = migrations::open_in_memory().expect("both schemas");
    commit_on(&mut connection, |tx| {
        apply_reference(tx, Some(&calendar), Some(&departments_2025))
    })
    .map(|(changed, _)| changed)
    .unwrap();
    commit_on(&mut connection, |tx| {
        apply_reference(tx, Some(&calendar), Some(&departments_2026))
    })
    .map(|(changed, _)| changed)
    .unwrap();

    let mut statement = connection
        .prepare(
            "SELECT id,value FROM recommended_courses
             WHERE json_extract(value,'$.code')='CSC.T241' AND json_extract(value,'$.group')='A'",
        )
        .unwrap();
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2, "both real cohorts must remain stored");
    for (expected_year, expected_guide) in [(2025, "guide_2025"), (2026, "guide_2026")] {
        let expected_id = format!("cohort:{expected_year}:recommended:cs:CSC.T241:A");
        let (_, raw) = rows.iter().find(|(id, _)| id == &expected_id).unwrap();
        let value: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(value["admissionYear"], expected_year);
        assert_eq!(value["departmentId"], "cs");
        assert!(value["provenance"]["guidePdf"]
            .as_str()
            .unwrap()
            .contains(&format!("/guide/{expected_guide}/gakubu1/")));
    }
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_independent_calendar_refresh_does_not_remove_guide_recommendations() {
    let calendar = serde_json::from_str(&isct_data("academic-calendar/2026.json")).unwrap();
    let departments = guide(2026);
    let mut connection = migrations::open_in_memory().unwrap();
    commit_on(&mut connection, |tx| {
        apply_reference(tx, Some(&calendar), Some(&departments))
    })
    .map(|(changed, _)| changed)
    .unwrap();
    let count = |db: &Connection| {
        db.query_row(
            "SELECT COUNT(*) FROM recommended_courses WHERE deleted_at IS NULL",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    let before = count(&connection);
    assert!(before > 0);
    commit_on(&mut connection, |tx| {
        apply_reference(tx, Some(&calendar), None)
    })
    .map(|(changed, _)| changed)
    .unwrap();
    assert_eq!(count(&connection), before);
    assert_eq!(
        commit_on(&mut connection, |tx| apply_reference(
            tx,
            None,
            Some(&departments)
        ))
        .map(|(changed, _)| changed)
        .unwrap(),
        0
    );
}
