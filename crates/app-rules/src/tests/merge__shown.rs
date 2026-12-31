use super::*;
use crate::test_support::{course, row, typed};
use crate::workspace::periods::default_teaching_periods;
use serde_json::json;

#[test]
fn configured_clock_fills_legacy_rows_without_retiming_explicit_meetings() {
    let mut teaching_periods = default_teaching_periods();
    teaching_periods[2].start_time = "13:00".into();
    let mut course: Course = row(&course(json!({"id":"c","termId":"2026-1Q","meetings":[
        {"periods":[5,6,7,8], "startTime":"", "endTime":""},
        {"periods":[], "startTime":"07:30", "endTime":"09:00"}
    ]})));
    set_clocks(&mut course, &teaching_periods);
    let clock = |index: usize| {
        let meeting = &course.meetings[index];
        (meeting.start_time.as_str(), meeting.end_time.as_str())
    };
    assert_eq!(clock(0), ("13:00", "17:05"));
    assert_eq!(clock(1), ("07:30", "09:00"));
}

/// The person's room goes by the slot, which needs the meeting's clock.
#[test]
fn a_room_of_the_persons_own_shows_on_a_meeting_stored_without_a_clock() {
    let mut workspace = typed(&json!({
        "selectedTerm":"2026-1Q",
        "courses":[{
            "id":"c", "termId":"2026-1Q",
            "title":"Course", "instructor":"",
            "overrides":{"rooms":[{"slot":"2026-1Q:1:1-2","room":"Mine","base":"School"}]},
            "meetings":[{"termIds":["2026-1Q"],"days":[1],"periods":[1,2],"room":"School"}]
        }]
    }));
    complete(&mut workspace, NaiveDate::from_ymd_opt(2026, 4, 13).unwrap()).unwrap();
    let meeting = &workspace.courses[0].meetings[0];
    assert_eq!(
        (meeting.room.as_str(), meeting.school_room.as_deref()),
        ("Mine", Some("School"))
    );
}
