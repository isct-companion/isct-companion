use crate::schedule::alternation::{class_group_choices, Alternation, Turn};
use crate::schedule::lesson_plan::course_classes;
use crate::schedule::occurrence::{occurrences_on_date, planning_week, AgendaOptions, Occurrence};
use crate::schedule::school_reads::SchoolReads;
use crate::test_support::{course, quarter, stored, stored_rows};
use crate::views::lecture_list::lecture_list;
use crate::views::tests::resolve_day_agenda;
use serde_json::{json, Value};

fn workspace() -> Value {
    let mut data = crate::test_support::workspace();
    for field in ["currentTerm", "selectedTerm"] {
        data[field] = json!("2026-3Q");
    }
    data["courses"] = json!([course(
        json!({"id":"ex","termId":"2026-3Q","offeringId":"202600215","title":"Exercises in Physics II English Class","code":"LAS.P106","color":"#526e91",
            "meetings":[{"days":[5],"periods":[7,8],"startTime":"15:25","endTime":"17:05","room":"M-B107"}]})
    )]);
    data["memberships"] = stored_rows(
        "memberships",
        json!([
            {"id":"m3","termId":"2026-3Q","courseId":"ex","status":"lms-member"},
            {"id":"m4","termId":"2026-4Q","courseId":"ex","status":"lms-member"}
        ]),
    );
    data["classSchedules"] = json!([{"id":"class-schedule:2026:2026-LAS.P106-EN","academicYear":2026,"courseCode":"LAS.P106",
    "offeringIds":["202600215"],"quarters":["3Q","4Q"],"sourceIds":["pdf"],"sessions":[
        {"date":"2026-10-02","kind":"orientation"},
        {"date":"2026-10-16","kind":"exercise","group":"red","number":"3Q-1"},
        {"date":"2026-10-23","kind":"exercise","group":"white","number":"3Q-1"},
        {"date":"2026-11-27","kind":"exam"},
        {"date":"2026-12-04","kind":"no-class"}
    ]}]);
    let mut fall = quarter(2026, "3Q", "2026-09-28", "2026-12-02");
    fall[0]["teachingRanges"] = json!([{"start":"2026-10-01","end":"2026-11-24"}]);
    data["academicCalendar"] = fall
        .into_iter()
        .chain(quarter(2026, "4Q", "2026-12-03", "2027-02-08"))
        .collect();
    data
}

fn blocks(workspace: &Value, term: &str, date: &str) -> Vec<Occurrence> {
    occurrences_on_date(workspace, term, date, AgendaOptions::default()).unwrap()
}

fn alternation(block: &Occurrence) -> &Alternation {
    block.alternation.as_ref().unwrap()
}

#[test]
fn published_sessions_show_only_the_chosen_group() {
    let mut data = workspace();
    data["classGroups"] = json!({"2026-3Q4Q":"white"});
    assert!(blocks(&data, "2026-3Q", "2026-10-16").is_empty());
    let white = &blocks(&data, "2026-3Q", "2026-10-23")[0];
    assert_eq!(alternation(white).turn, Some(Turn::White));
    assert_eq!(alternation(white).number.as_deref(), Some("3Q-1"));
    let orientation = &blocks(&data, "2026-3Q", "2026-10-02")[0];
    assert_eq!(alternation(orientation).turn, Some(Turn::All));
    // Unlisted dates and published cancellations have no block.
    assert!(blocks(&data, "2026-3Q", "2026-10-30").is_empty());
    assert!(blocks(&data, "2026-4Q", "2026-12-04").is_empty());
    // The exam falls after the teaching range but is a published session.
    let exam = &blocks(&data, "2026-3Q", "2026-11-27")[0];
    assert_eq!(alternation(exam).session.as_deref(), Some("exam"));
    // A published date is that of the meeting on its weekday only.
    let friday = data["courses"][0]["meetings"][0].clone();
    let mut monday = friday.clone();
    monday["days"] = json!([1]);
    data["courses"][0]["meetings"] = json!([friday, monday]);
    assert_eq!(blocks(&data, "2026-3Q", "2026-10-23").len(), 1);
}

#[test]
fn a_course_planned_from_last_years_syllabus_ignores_that_years_dates() {
    let mut data = workspace();
    data["memberships"] = json!([]);
    data["courses"][0]["source"] = json!({"provider":"kyomu"});
    data["planItems"] = stored_rows(
        "planItems",
        json!([{"id":"p","termId":"2027-3Q","courseId":"ex","offeringId":"202600215"}]),
    );
    let next = json!([
        {"id":"start","academicYear":2027,"quarter":"3Q","date":"2027-09-27","type":"quarter-start","teachingRanges":[{"start":"2027-10-01","end":"2027-11-24"}]},
        {"id":"end","academicYear":2027,"quarter":"3Q","date":"2027-12-02","type":"quarter-end"}
    ]);
    let calendar = data["academicCalendar"].as_array_mut().unwrap();
    calendar.extend(next.as_array().unwrap().iter().cloned());
    // 2026's sessions leave the class weekly in 2027, not off every week.
    let friday = &blocks(&data, "2027-3Q", "2027-10-15")[0];
    assert!(!alternation(friday).scheduled);
    let choices = class_group_choices(&data, "2026-10-15");
    assert!(choices.iter().all(|choice| choice.next.is_none()));
}

#[test]
fn exercise_and_lab_share_their_slot_without_a_schedule() {
    let mut data = workspace();
    data["classSchedules"] = json!([]);
    data["courses"].as_array_mut().unwrap().extend([
        course(json!({"id":"lab","termId":"2026-3Q","title":"Physics Experiment II","code":"LAS.P108","color":"#8a5a44",
            "meetings":[{"days":[5],"startTime":"16:00","endTime":"17:05","room":"S-B101"}]})),
        course(json!({"id":"other","termId":"2026-3Q","title":"Seminar","code":"LAH.S101","color":"#445566",
            "meetings":[{"days":[5],"periods":[7,8],"startTime":"15:25","endTime":"17:05","room":""}]})),
    ]);
    data["memberships"].as_array_mut().unwrap().extend([
        stored(
            "memberships",
            json!({"id":"m5","termId":"2026-3Q","courseId":"lab","status":"lms-member"}),
        ),
        stored(
            "memberships",
            json!({"id":"m6","termId":"2026-3Q","courseId":"other","status":"lms-member"}),
        ),
    ]);
    let check = |blocks: &[Occurrence]| {
        let shared = blocks
            .iter()
            .find(|row| row.course_id.as_deref() == Some("ex"))
            .unwrap();
        assert_eq!(blocks.len(), 2, "the lab folds into the exercise block");
        // One block names both courses and both rooms.
        for part in [
            "Exercises in Physics II English Class",
            "Physics Experiment II",
        ] {
            assert!(shared.title.contains(part), "{}", shared.title);
        }
        for room in ["M-B107", "S-B101"] {
            assert!(shared.room.contains(room), "{}", shared.room);
        }
        // Without a published schedule the shared block stays weekly.
        assert!(!alternation(shared).scheduled && alternation(shared).turn.is_none());
        let pair = alternation(shared).pair.as_ref().unwrap();
        assert_eq!((pair[0].course_id.as_str(), pair[1].course_id.as_str()), ("ex", "lab"));
        // The pair is not a clash, but another course in the slot still is.
        assert_eq!(shared.conflict_with.as_deref(), Some(&["Seminar".to_owned()][..]));
    };
    check(&resolve_day_agenda(&data, "2026-3Q", "2026-10-30"));
    let week = planning_week(&data, &Default::default(), "2026-3Q").unwrap();
    check(&week.days[4].blocks);
    assert_eq!(week.conflict_count, 1);
    // The lab's own timeline still finds the shared block.
    let now = chrono::DateTime::parse_from_rfc3339("2026-10-30T15:30:00+09:00").unwrap();
    let list = lecture_list(&data, &SchoolReads::fixture(&data), "2026-3Q", now).unwrap();
    let pair: Vec<_> = list
        .courses
        .iter()
        .map(|course| course.id.as_str())
        .filter(|id| matches!(*id, "ex" | "lab"))
        .collect();
    assert_eq!(pair, ["ex", "lab"]);
    assert!(list.next_by_course["ex"].in_class);
    let lab = &list.next_by_course["lab"];
    assert!(!lab.in_class);
    assert_eq!(lab.room, "S-B101");
    let classes = course_classes(&data, &SchoolReads::fixture(&data), "lab").unwrap();
    assert!(classes
        .iter()
        .any(|class| class.date == "2026-10-30" && class.start_time == "16:00"));
}

#[test]
fn choices_name_the_next_group_session() {
    let choices = class_group_choices(&workspace(), "2026-10-15");
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].semester, "2026-3Q4Q");
    assert!(choices[0].needs_choice && choices[0].courses[0].scheduled);
    assert_eq!(choices[0].terms, ["2026-3Q", "2026-4Q"]);
    let next = choices[0].next.as_ref().unwrap();
    assert_eq!((next.date.as_str(), next.turn), ("2026-10-16", Turn::Red));
}
