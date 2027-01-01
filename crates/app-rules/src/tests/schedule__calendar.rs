use super::*;
use crate::test_support::typed;
use serde_json::json;

#[test]
fn current_term_uses_profile_then_calendar_then_selected_term() {
    let date = chrono::NaiveDate::from_ymd_opt(2026, 6, 4).unwrap();
    let profile = json!({
        "academicProfile": {"years":[{"academicYear":2026,"quarterStarts":{
            "1Q":"2026-04-01","2Q":"2026-06-05","3Q":"2026-10-01","4Q":"2026-12-01"
        }}]},
        "academicCalendar":[{"date":"2026-06-01","type":"quarter-start","academicYear":2026,"quarter":"2Q"}]
    });
    assert_eq!(current_term_for(&typed(&profile), date), "2026-1Q");
    let calendar = json!({
        "academicProfile":{"years":[]},
        "academicCalendar":[{"date":"2026-06-01","type":"quarter-start","academicYear":2026,"quarter":"2Q"}]
    });
    assert_eq!(current_term_for(&typed(&calendar), date), "2026-2Q");
    assert_eq!(
        current_term_for(
            &typed(&json!({
                "selectedTerm":"2027-3Q",
                "academicProfile":{"years":[{"academicYear":2027,"quarterStarts":{
                    "1Q":"","2Q":"","3Q":"","4Q":""
                }}]},
                "academicCalendar":[]
            })),
            chrono::NaiveDate::from_ymd_opt(2027, 2, 1).unwrap()
        ),
        "2027-3Q"
    );
}
