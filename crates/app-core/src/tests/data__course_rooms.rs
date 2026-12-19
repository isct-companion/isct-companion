use super::*;
use crate::subscriptions::tests::{isct_data, offering};

/// CAP.H204 moved without a syllabus update-date change between these two releases.
#[test]
fn published_room_change_reaches_the_store_once() {
    let old = offering(
        include_str!("../../tests/fixtures/subscriptions/data/2026/before.json"),
        "202602729",
    );
    let new = offering(
        include_str!("../../tests/fixtures/subscriptions/data/2026/after.json"),
        "202602729",
    );
    let mut connection = migrations::open_in_memory().unwrap();
    commit_on(&mut connection, |tx| {
        DataStore::catalog_upsert_offerings_in(tx, std::slice::from_ref(&old))?;
        let before = course_merge::offerings_by_id(tx, ["202602729"])?;
        DataStore::catalog_upsert_offerings_in(tx, &[new])?;
        record_changes(tx, &before)?;
        let after = course_merge::offerings_by_id(tx, ["202602729"])?;
        record_changes(tx, &after)?;
        let notices = changes(tx)?;
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].rooms, [("M-157".to_owned(), "M-103".to_owned())]);
        Ok::<_, DataError>(())
    })
    .unwrap();
}

/// PHY.P610 publishes two simultaneous rooms as two syllabus rows.
#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_finder_and_timetable_keep_both_rooms_in_one_meeting() {
    let row = offering(&isct_data("courses/2026/graduate-1.json"), "202604216");
    let meetings = app_rules::merge::catalog::catalog_meetings(
        &row,
        &crate::schedule::default_teaching_periods(),
    )
    .unwrap();
    let request = serde_json::from_value(
        json!({"year":2026,"term":"2026-1Q","includeIneligible":true,"keys":[]}),
    )
    .unwrap();
    let found =
        crate::course_query::finder_page(&json!({}), vec![row], Default::default(), request)
            .unwrap();
    let course = &found.rows[0].course;
    for slots in [&meetings, &course["schedule"]] {
        assert_eq!(slots.as_array().unwrap().len(), 1);
        assert_eq!(slots[0]["room"], "M-143B, M-102");
    }
}
