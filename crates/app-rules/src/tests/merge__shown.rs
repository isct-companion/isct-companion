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
