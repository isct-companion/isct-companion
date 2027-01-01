use super::*;
use crate::store::{commit_on, migrations, versioned::records};
use crate::test_support::isct_data;
use app_rules::workspace::contracts::RecommendedCourse;
use rusqlite::Connection;

fn guide(year: i32) -> Departments {
    serde_json::from_str(&isct_data(&format!("departments-v2/{year}.json"))).unwrap()
}

/// Commits a published calendar or guide; how many rows changed.
fn applied(
    connection: &mut Connection,
    calendar: Option<&AcademicCalendar>,
    departments: Option<&Departments>,
) -> usize {
    commit_on(connection, |tx| apply_reference(tx, calendar, departments))
        .unwrap()
        .0
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_stored_recommendations_are_namespaced_and_tagged_by_admission_cohort() {
    let calendar = serde_json::from_str(&isct_data("academic-calendar/2026.json")).unwrap();
    let departments_2025 = guide(2025);
    let departments_2026 = guide(2026);
    let mut connection = migrations::open_in_memory().expect("both schemas");
    applied(&mut connection, Some(&calendar), Some(&departments_2025));
    applied(&mut connection, Some(&calendar), Some(&departments_2026));

    for department in &departments_2026.departments {
        let stored: Vec<RecommendedCourse> = records(
            &connection,
            "WHERE t.admission_year=2026 AND t.department_id=?1 ORDER BY t.position",
            [&department.id],
        )
        .unwrap();
        assert_eq!(stored.len(), department.recommended.len(), "{}", department.id);
        for (position, (row, course)) in stored.iter().zip(&department.recommended).enumerate() {
            assert_eq!(row.position as usize, position);
            assert_eq!((&row.course.code, &row.course.group), (&course.code, &course.group));
        }
    }

    let rows: Vec<RecommendedCourse> =
        records(&connection, "WHERE t.code='CSC.T241' AND t.\"group\"='A'", []).unwrap();
    assert_eq!(rows.len(), 2, "both real cohorts must remain stored");
    for (expected_year, expected_guide) in [(2025, "guide_2025"), (2026, "guide_2026")] {
        let expected_id = format!("cohort:{expected_year}:recommended:cs:CSC.T241:A");
        let course = rows.iter().find(|row| row.meta.id == expected_id).unwrap();
        assert_eq!((course.admission_year, course.department_id.as_str()), (expected_year, "cs"));
        let pdf = course.provenance.as_ref().unwrap().guide_pdf.as_deref();
        assert!(pdf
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
    applied(&mut connection, Some(&calendar), Some(&departments));
    let count = |db: &Connection| {
        db.query_row("SELECT COUNT(*) FROM recommended_courses WHERE deleted_at IS NULL", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    let before = count(&connection);
    assert!(before > 0);
    applied(&mut connection, Some(&calendar), None);
    assert_eq!(count(&connection), before);
    assert_eq!(applied(&mut connection, None, Some(&departments)), 0);
}
