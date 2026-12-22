use super::*;
use crate::workspace::periods::default_teaching_periods;
use serde_json::json;

#[test]
fn configured_clock_fills_legacy_rows_without_retiming_explicit_meetings() {
    let mut teaching_periods = default_teaching_periods();
    teaching_periods[2].start_time = "13:00".into();
    let mut workspace = json!({
        "academicProfile":{"teachingPeriods":teaching_periods},
        "courses":[{"meetings":[
            {"periods":[5,6,7,8], "startTime":"", "endTime":""},
            {"periods":[], "startTime":"07:30", "endTime":"09:00"}
        ]}]
    });
    normalize_meeting_clocks(&mut workspace).unwrap();
    assert_eq!(workspace["courses"][0]["meetings"][0]["startTime"], "13:00");
    assert_eq!(workspace["courses"][0]["meetings"][0]["endTime"], "17:05");
    assert_eq!(workspace["courses"][0]["meetings"][1]["startTime"], "07:30");
    assert_eq!(workspace["courses"][0]["meetings"][1]["endTime"], "09:00");
}

/// The person's room goes by the slot, which needs the meeting's clock.
#[test]
fn a_room_of_the_persons_own_shows_on_a_meeting_stored_without_a_clock() {
    let mut workspace = json!({
        "selectedTerm":"2026-1Q",
        "courses":[{
            "title":"Course", "instructor":"",
            "overrides":{"rooms":[{"slot":"2026-1Q:1:1-2","room":"Mine","base":"School"}]},
            "meetings":[{"termIds":["2026-1Q"],"days":[1],"periods":[1,2],"room":"School"}]
        }]
    });
    complete(
        &mut workspace,
        NaiveDate::from_ymd_opt(2026, 4, 13).unwrap(),
    )
    .unwrap();
    let meeting = &workspace["courses"][0]["meetings"][0];
    assert_eq!(
        (&meeting["room"], &meeting["schoolRoom"]),
        (&json!("Mine"), &json!("School"))
    );
}
