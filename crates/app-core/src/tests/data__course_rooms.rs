use app_local::test_support::{isct_data, offering};
use app_rules::test_support::typed;
use app_rules::workspace::contracts::Offering;
use serde_json::json;

/// PHY.P610 publishes two simultaneous rooms as two syllabus rows.
#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_finder_and_timetable_keep_both_rooms_in_one_meeting() {
    let mut row = offering(&isct_data("courses/2026/graduate-1.json"), "202604216");
    // What the store adds to an import's row.
    for (field, value) in [
        ("rev", json!(1)),
        ("updatedAt", json!("")),
        ("updatedBy", json!("")),
    ] {
        row[field] = value;
    }
    let row: Offering = serde_json::from_value(row).unwrap();
    let meetings = app_rules::merge::catalog::catalog_meetings(
        &row,
        &app_rules::workspace::periods::default_teaching_periods(),
    )
    .unwrap();
    let request = serde_json::from_value(
        json!({"year":2026,"term":"2026-3Q","includeIneligible":true,"keys":[]}),
    )
    .unwrap();
    let found = crate::read_models::finder::finder_page(
        &typed(&json!({})),
        vec![row],
        Default::default(),
        request,
    )
    .unwrap();
    let course = &found.rows[0].course;
    for slots in [&json!(meetings), &course["schedule"]] {
        assert_eq!(slots.as_array().unwrap().len(), 1);
        assert_eq!(slots[0]["room"], "M-143B, M-102");
    }
}
