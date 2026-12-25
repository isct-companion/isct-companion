use crate::announcements::RunningApp;
use crate::error::RuleError;
use crate::files::names::folder_name;
use crate::freshness::Key;
use crate::schedule::axis::timetable_axis;
use crate::schedule::calendar::academic_year_calendar;
use crate::schedule::course_scope::course_terms;
use crate::schedule::credits::declared_term_credits;
use crate::schedule::exams::{
    corrected_exam_override, effective_change, exam_association, exam_views, linked_exam_override,
    marked_session_override, removed_exam_override, upcoming_exams, ExamCorrection, ExamView,
};
use crate::schedule::lesson_plan::{course_classes, ClassDayDraft, ClassDayEdit, ClassStatus};
use crate::schedule::occurrence::problems::{schedule_problems, ScheduleProblemKind};
use crate::schedule::occurrence::{
    intensive_days, occurrences_on_date, planning_week, scheduled_courses, AgendaOptions, GridSlot,
    Occurrence, OccurrenceKind, SessionMark,
};
use crate::schedule::reminders::{notification_plan, NotificationPlan, NotificationPriority};
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::{
    deadline_view, next_assignment_boundary, task_view, AssignmentState, CountdownComponent,
    CountdownUnit, DeadlineState, HandInAvailability, TaskDeadlineView,
};
use crate::schedule::{calendar, exams, occurrence};
use crate::views::assignment_board::assignment_board;
use crate::views::course_content;
use crate::views::course_content::{course_content, CourseContent};
use crate::views::course_detail::{assignment_detail, course_detail, files_of};
use crate::views::event_form::NewEventDraft;
use crate::views::ics::{
    export_calendar_ics, export_quarter_ics, percent_encode, CalendarExportScope,
};
use crate::views::lecture_list;
use crate::views::overview::WorkspaceOverview;
use crate::views::query::{WorkspaceQuery, WorkspaceQueryResult};
use crate::views::search::lecture_search;
use crate::views::timetable;
use crate::views::timetable::{calendar_between, DatedAgenda, TimetablePage};
use crate::views::today;
use crate::views::today::{
    deadline_item, today_view, unseen_recent, DeadlineItem, RecentItem, TodayPhase, TodayView,
};
use crate::views::today_agenda::{AgendaStatus, TodayAgenda};
use crate::views::widgets;
use crate::workspace::academic_profile::validate_academic_profile;
use crate::workspace::changes::{fed_fields, WorkspaceChange};
use crate::workspace::checks::{EventCheck, EventProblem};
use crate::workspace::colors::display_color;
use crate::workspace::colors::COURSE_PALETTE;
use crate::workspace::dates::{japan_today, parse_timestamp, Term};
use crate::workspace::notifications::DEFAULT_ASSIGNMENT_LEADS;
use crate::workspace::periods::{default_teaching_periods, teaching_periods, TeachingPeriod};
use crate::workspace::records::{array, merge_object};
use crate::workspace::rows;
use crate::workspace::rows::{read, shown};
use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use serde_json::{json, Value};

/// `query` as these tests ask it. A request whose answer turns on the moment
/// names it, and no alert is asked for.
fn query(
    workspace: &Value,
    school: &SchoolReads,
    request: WorkspaceQuery,
) -> Result<WorkspaceQueryResult, RuleError> {
    let now = Utc.with_ymd_and_hms(2026, 4, 13, 0, 0, 0).unwrap();
    let app = RunningApp {
        platform: "macos",
        version: None,
    };
    super::query::query(workspace, school, request, now, app)
}

/// One date's blocks with the published exams, as every agenda draws them.
pub(crate) fn resolve_day_agenda(workspace: &Value, term: &str, date: &str) -> Vec<Occurrence> {
    let school = SchoolReads::fixture(workspace);
    let sessions = occurrence::CourseSessions::for_term(workspace, &school, term).unwrap();
    sessions.agenda_on(date, AgendaOptions::default()).unwrap()
}

fn days_between(data: &Value, from: &str, to: &str) -> Vec<DatedAgenda> {
    calendar_between(data, &SchoolReads::fixture(data), from, to).unwrap()
}

fn timetable_weeks(data: &Value, monday: &str, reach: u8) -> Vec<TimetablePage> {
    let request = WorkspaceQuery::TimetableWeeks {
        monday: monday.into(),
        reach,
    };
    let WorkspaceQueryResult::TimetableWeeks(weeks) =
        query(data, &SchoolReads::fixture(data), request).unwrap()
    else {
        panic!("timetable weeks expected")
    };
    weeks
}

fn overview(data: &Value, term: &str) -> WorkspaceOverview {
    let request = WorkspaceQuery::WorkspaceOverview { term: term.into() };
    let WorkspaceQueryResult::WorkspaceOverview(view) =
        query(data, &SchoolReads::fixture(data), request).unwrap()
    else {
        panic!("overview expected")
    };
    view
}

fn today_at(data: &Value, now: &str) -> TodayView {
    let request = WorkspaceQuery::Today { now: now.into() };
    let WorkspaceQueryResult::Today(view) =
        query(data, &SchoolReads::fixture(data), request).unwrap()
    else {
        panic!("today expected")
    };
    view
}

/// `row` with every field the contract requires of a course: a row without
/// one cannot be stored, so no view holds it.
pub(crate) fn course(row: Value) -> Value {
    let mut full = json!({
        "kind":"course", "rev":1, "updatedAt":"2026-04-01T00:00:00Z", "updatedBy":"test",
        "code":"", "title":"", "instructor":"", "credits":0, "color":"#526e91",
        "creditSplit":{"lecture":0,"exercise":0,"lab":0}, "instructionLanguage":"ja",
        "source":{"provider":"school"}, "meetings":[]
    });
    merge_object(&mut full, row);
    full["meetings"] = meetings(full["meetings"].take());
    full
}

fn courses(rows: Value) -> Value {
    array(&json!({ "rows": rows }), "rows")
        .iter()
        .cloned()
        .map(course)
        .collect()
}

/// `row` likewise as one of the document's `field`.
pub(crate) fn stored(field: &str, row: Value) -> Value {
    let mut full = match field {
        "memberships" => {
            json!({"kind":"membership","status":"registered","evidence":{"provider":"school"}})
        }
        "events" => json!({"kind":"event","title":"","room":""}),
        "intensiveSchedules" => json!({"from":"","to":"","periods":[1,2]}),
        "scheduleOverrides" => json!({"hidden":false}),
        "assignments" => json!({
            "kind":"assignment","courseId":"","title":"","details":"","source":{"provider":"lms"}
        }),
        "exams" => json!({
            "academicYear":2026,"level":"undergraduate","quarter":"1Q","label":{},
            "rooms":[],"status":"scheduled","sourceIds":[],"sourcePages":[]
        }),
        "planItems" => json!({"kind":"plan-item","state":"planned"}),
        field => panic!("no defaults for {field}"),
    };
    merge_object(
        &mut full,
        json!({"id":field,"rev":1,"updatedAt":"2026-04-01T00:00:00Z","updatedBy":"test"}),
    );
    merge_object(&mut full, row);
    full
}

pub(crate) fn stored_rows(field: &str, rows: Value) -> Value {
    array(&json!({ "rows": rows }), "rows")
        .iter()
        .map(|each| stored(field, each.clone()))
        .collect()
}

/// `row` likewise as one meeting of a course.
pub(crate) fn meeting(row: Value) -> Value {
    let mut full = json!({"days":[],"periods":[],"startTime":"","endTime":"","room":""});
    merge_object(&mut full, row);
    full
}

fn meetings(rows: Value) -> Value {
    array(&json!({ "rows": rows }), "rows")
        .iter()
        .cloned()
        .map(meeting)
        .collect()
}

pub(crate) fn workspace() -> Value {
    json!({
        "currentTerm":"2026-1Q", "selectedTerm":"2026-1Q", "terms":[],
        "settings":{"contentLanguage":"en","notifications":{"classes":true,"assignments":true,"classLeadMinutes":10}},
        "academicProfile":{"years":[]},
        "courses":[course(json!({"id":"course","termId":"2026-1Q","title":"授業, A; B","code":"CSC.T241","meetings":[{"days":[1],"startTime":"08:50","endTime":"10:30","room":"M-101"}]}))],
        "memberships":stored_rows("memberships", json!([{"id":"member","termId":"2026-1Q","courseId":"course","status":"registered","evidence":{"provider":"school"}}])),
        "planItems":[], "events":[], "intensiveSchedules":[], "exceptions":[], "scheduleOverrides":[], "exams":[], "assignments":[], "registrations":[], "importantDates":[],
        "academicCalendar":[
          {"id":"calendar:2026:quarter-start:1Q","academicYear":2026,"quarter":"1Q","date":"2026-04-07","type":"quarter-start","label":{"en":"start"},"teachingRanges":[{"start":"2026-04-07","end":"2026-05-27"}]},
          {"id":"calendar:2026:quarter-end:1Q","academicYear":2026,"quarter":"1Q","date":"2026-06-09","type":"quarter-end","label":{"en":"end"}}
        ]
    })
}

/// One row of 1Q's exam timetable for `workspace`'s course.
fn timetable_row(id: &str, kind: &str, date: &str, periods: [u8; 2]) -> Value {
    stored(
        "exams",
        json!({"id":id,"kind":kind,"sourceKey":format!("reference:{id}"),"academicYear":2026,"quarter":"1Q","courseCode":"CSC.T241","date":date,"periods":periods,"room":{"ja":"W8E-E207"},"label":{"ja":"授業"},"status":"scheduled"}),
    )
}

/// Marks a session as `MarkSession` does: an exam row's correction in
/// `scheduleOverrides`, a class session's change as session records.
fn mark_session(data: &mut Value, key: &str, mark: &str) {
    if exams::is_exam_key(&SchoolReads::fixture(data), key) {
        let change = marked_session_override(data, &SchoolReads::fixture(data), key, mark).unwrap();
        let rows = data["scheduleOverrides"].as_array_mut().unwrap();
        rows.retain(|row| row["targetKey"] != key);
        if let Some(mut row) = change {
            row["id"] = json!(key);
            rows.push(stored("scheduleOverrides", row));
        }
        return;
    }
    convert(data);
    let mark = match mark {
        "class" => SessionMark::Class,
        "exam" => SessionMark::Exam,
        "quiz" => SessionMark::Quiz,
        _ => SessionMark::Cancelled,
    };
    let school = SchoolReads::fixture(data);
    let done = occurrence::session_write(data, &school, key, occurrence::SessionChange::Mark(mark))
        .unwrap_or_else(|error| panic!("{key}: {error:?}"));
    store_session(data, &done);
}

/// Converts what the workspace holds in the old session format, as the store
/// does before it writes (slotledger `7crxyp`).
fn convert(data: &mut Value) {
    let school = SchoolReads::fixture(data);
    let conversion =
        occurrence::convert_legacy_sessions(data, &school, &legacy_rows(data)).unwrap();
    if conversion.is_empty() {
        return;
    }
    if !data["sessionRecords"].is_array() {
        data["sessionRecords"] = json!([]);
    }
    // A record of an id held already takes its place, as the newer copy of
    // it the store merges in would.
    let rows = data["sessionRecords"].as_array_mut().unwrap();
    rows.retain(|row| {
        !conversion
            .records
            .iter()
            .any(|record| record["id"] == row["id"])
    });
    rows.extend(conversion.records);
    data["scheduleOverrides"]
        .as_array_mut()
        .unwrap()
        .retain(|row| !conversion.retired.iter().any(|id| row["id"] == id.as_str()));
    for (course, dates) in conversion.converted_dates {
        for row in data["courses"].as_array_mut().unwrap() {
            if row["id"] != course.as_str() {
                continue;
            }
            if let Some(listed) = row["overrides"]["extraClasses"].as_array_mut() {
                listed.retain(|date| date.as_str().is_none_or(|date| !dates.contains(date)));
            }
        }
    }
}

/// The old-format rows a store would hand the conversion, with the write
/// history a merge reads: the session rows as stored, and each course's
/// overlay as a row saved before them.
fn legacy_rows(data: &Value) -> occurrence::LegacyRows {
    use crate::schedule::session_diff::Stamp;
    let history = |kind: &str, row: &Value| {
        let written = crate::merge::edit_history::written(kind, row);
        let stamp = |(ms, rev, device)| Stamp(ms, rev, device);
        occurrence::StoredHistory {
            fields: written
                .fields
                .into_iter()
                .map(|(u, at)| (u, stamp(at)))
                .collect(),
            deleted: written.deleted.map(stamp),
        }
    };
    let overrides = data["scheduleOverrides"].as_array().into_iter().flatten();
    let courses = data["courses"].as_array().into_iter().flatten();
    occurrence::LegacyRows {
        schedule_overrides: overrides
            .map(|row| (row.clone(), history("schedule_overrides", row)))
            .collect(),
        course_overrides: courses
            .filter(|course| course["overrides"].is_object())
            .map(|course| {
                let mut row = course["overrides"].clone();
                row["id"] = json!(format!("{}-overlay", course["id"].as_str().unwrap()));
                row["courseId"] = course["id"].clone();
                row["rev"] = json!(1);
                row["updatedAt"] = json!("2026-03-01T00:00:00Z");
                row["updatedBy"] = json!("test");
                let at = history("course_overrides", &row);
                (row, at)
            })
            .collect(),
    }
}

/// Stores a session write into the workspace as the store would: each record
/// under its id, a new one under a fresh id, each later than the last.
fn store_session(data: &mut Value, done: &occurrence::SessionWrite) {
    let (put, delete) = done.writes().unwrap();
    if !data["sessionRecords"].is_array() {
        data["sessionRecords"] = json!([]);
    }
    let rows = data["sessionRecords"].as_array_mut().unwrap();
    rows.retain(|row| !delete.iter().any(|id| row["id"] == id.as_str()));
    for (id, mut content) in put {
        let written = rows.len() + delete.len() + 1;
        let id = id.unwrap_or_else(|| format!("record-{written}"));
        rows.retain(|row| row["id"] != id.as_str());
        content["id"] = json!(id);
        content["rev"] = json!(written);
        content["updatedAt"] = json!(format!("2026-01-01T00:{:02}:00Z", written % 60));
        content["updatedBy"] = json!("test");
        rows.push(content);
    }
}

#[test]
fn planning_template_and_dated_festival_view_keep_distinct_semantics() {
    let mut data = workspace();
    data["currentTerm"] = json!("2026-3Q");
    data["selectedTerm"] = json!("2026-3Q");
    data["courses"][0]["termId"] = json!("2026-3Q");
    data["memberships"][0]["termId"] = json!("2026-3Q");
    data["courses"][0]["meetings"][0]["days"] = json!([2, 5]);
    data["academicCalendar"] = json!([
        {"id":"calendar:2026:quarter-start:3Q","academicYear":2026,"quarter":"3Q","date":"2026-09-28","type":"quarter-start","label":{"en":"3Q starts"}},
        {"id":"calendar:2026:quarter-end:3Q","academicYear":2026,"quarter":"3Q","date":"2026-12-02","type":"quarter-end","label":{"en":"3Q ends"}},
        {"id":"festival","academicYear":2026,"date":"2026-10-09","type":"no-class","label":{"en":"No classes due to Campus Festival","ja":"工大祭のため授業休み"}}
    ]);
    data["events"] = stored_rows(
        "events",
        json!([{"id":"seminar","termId":"2026-3Q","days":[1],"title":"Seminar","room":"","startTime":"18:00","endTime":"19:00"}]),
    );

    let template = planning_week(&data, &Default::default(), "2026-3Q").unwrap();
    assert_eq!(template.days[4].blocks.len(), 1);
    assert_eq!(template.week_length, 5);
    let weeks = timetable_weeks(&data, "2026-10-05", 0);
    // The phones' class timetable shows the weekly events added there.
    assert!(weeks[0].agendas[0]
        .occurrences
        .iter()
        .any(|b| b.id == "seminar"));
    // Without a weekend class the week runs Monday to Friday, and a weekend
    // day opens the coming week.
    assert_eq!(weeks[0].agendas.len(), 5);
    let school = SchoolReads::fixture(&data);
    let opens =
        |date: &str, data: &Value| timetable::class_week_monday(data, &school, date).unwrap();
    assert_eq!(opens("2026-10-07", &data), "2026-10-05");
    assert_eq!(opens("2026-10-10", &data), "2026-10-12");
    let friday = weeks[0]
        .agendas
        .iter()
        .find(|day| day.date == "2026-10-09")
        .unwrap();
    assert_eq!(friday.occurrences.len(), 1);
    assert_eq!(friday.occurrences[0].cancelled, Some(true));
    assert!(friday.no_classes);
    assert_eq!(
        friday.calendar_notice.as_deref(),
        Some("No classes due to Campus Festival")
    );
    let list = lecture_list::lecture_list(
        &data,
        &SchoolReads::fixture(&data),
        "2026-3Q",
        parse_timestamp("2026-10-08T18:00:00+09:00").unwrap(),
    )
    .unwrap();
    assert_eq!(list.next_by_course["course"].date, "2026-10-13");
    // The day's calendar row reaches the shell with its label already read.
    assert_eq!(
        friday.calendar_state.as_ref().unwrap()["label"],
        "No classes due to Campus Festival"
    );
    assert!(
        occurrences_on_date(&data, "2026-3Q", "2026-10-09", AgendaOptions::default())
            .unwrap()
            .is_empty()
    );

    // A Saturday event of the quarter adds Saturday to every week of it,
    // and Saturday then opens its own week; Sunday still looks ahead.
    data["events"].as_array_mut().unwrap().push(stored("events", json!({"id":"club","termId":"2026-3Q","days":[6],"title":"Club","room":"","startTime":"10:00","endTime":"12:00"})));
    let template = planning_week(&data, &Default::default(), "2026-3Q").unwrap();
    assert_eq!(template.week_length, 6);
    let weeks = timetable_weeks(&data, "2026-11-02", 1);
    assert!(weeks.iter().all(|week| week.agendas.len() == 6));
    let school = SchoolReads::fixture(&data);
    let opens = |date: &str| timetable::class_week_monday(&data, &school, date).unwrap();
    assert_eq!(opens("2026-10-10"), "2026-10-05");
    assert_eq!(opens("2026-10-11"), "2026-10-12");
}

/// `approach/language-model`: one rule picks every school text.
#[test]
fn school_text_reads_in_the_content_language_and_falls_back_to_the_other() {
    use crate::text::locale::pick;
    use crate::text::locale::ContentLanguage;
    // The setting decides; on automatic a Japanese or Chinese UI reads
    // Japanese and any other UI English.
    for (settings, expected) in [
        (
            json!({"contentLanguage":"en","locale":"ja"}),
            ContentLanguage::En,
        ),
        (
            json!({"contentLanguage":"ja","locale":"en"}),
            ContentLanguage::Ja,
        ),
        (
            json!({"contentLanguage":"auto","locale":"zh"}),
            ContentLanguage::Ja,
        ),
        (json!({"locale":"ja"}), ContentLanguage::Ja),
        (json!({"locale":"en"}), ContentLanguage::En),
        (json!({}), ContentLanguage::En),
    ] {
        let workspace = json!({ "settings": settings });
        assert_eq!(ContentLanguage::of(&workspace), expected, "{settings}");
    }
    let both = json!({"ja":"日本語","en":"English"});
    assert_eq!(pick(Some(&both), ContentLanguage::Ja), Some("日本語"));
    assert_eq!(pick(Some(&both), ContentLanguage::En), Some("English"));
    // The other language fills a gap; blank text counts as missing, so it
    // never hides the other language.
    let japanese = json!({"ja":"日本語"});
    assert_eq!(pick(Some(&japanese), ContentLanguage::En), Some("日本語"));
    let blank = json!({"ja":"  ","en":"English"});
    assert_eq!(pick(Some(&blank), ContentLanguage::Ja), Some("English"));
    assert_eq!(pick(Some(&json!({"ja":""})), ContentLanguage::Ja), None);
    assert_eq!(pick(None, ContentLanguage::Ja), None);
    // A plain string is one language's text and reads as it is.
    assert_eq!(
        pick(Some(&json!("Lab trip")), ContentLanguage::Ja),
        Some("Lab trip")
    );
    assert_eq!(pick(Some(&json!("")), ContentLanguage::Ja), None);
}

#[test]
fn period_backed_meetings_follow_profile_clock_while_custom_clocks_stay_explicit() {
    let mut data = workspace();
    let mut table = default_teaching_periods();
    table[2].start_time = "13:00".into();
    data["academicProfile"]["teachingPeriods"] = serde_json::to_value(table).unwrap();
    data["courses"][0]["meetings"] = meetings(json!([
        {"days":[1],"periods":[5,6,7,8],"startTime":"13:30","endTime":"17:05","room":"M-101"},
        {"days":[1],"periods":[],"startTime":"07:30","endTime":"09:00","room":"Custom"}
    ]));

    let template = planning_week(&data, &Default::default(), "2026-1Q").unwrap();
    assert_eq!(template.days[0].blocks[0].start_time, "07:30");
    assert_eq!(template.days[0].blocks[1].start_time, "13:00");
    assert_eq!(template.days[0].blocks[1].end_time, "17:05");
}

#[test]
fn one_bad_stored_record_is_reported_without_hiding_the_rest_of_the_day() {
    let mut data = workspace();
    data["events"] = stored_rows(
        "events",
        json!([
            {"id":"good","termId":"2026-1Q","title":"Study","room":"","days":[1],"startTime":"18:00","endTime":"19:00"}
        ]),
    );
    data["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([
            {"id":"descending","targetKey":"course-weekly-0-2026-04-13","targetKind":"course","date":"2026-04-14","periods":[5,3],"room":"Elsewhere","mark":"exam","hidden":false},
            {"id":"wrapped","targetKey":"elsewhere","targetKind":"course","periods":[257,258],"hidden":false}
        ]),
    );
    data["courses"].as_array_mut().unwrap().push(course(json!({
        "id":"bad-course", "termId":"2026-1Q", "title":"Broken course",
        "code":"BAD.1", "color":"#000000",
        "meetings":[{"days":[1],"periods":[1,3],"startTime":"09:00","endTime":"10:00","room":""}]
    })));
    // A row no version of the contract reads.
    data["courses"].as_array_mut().unwrap().push(course(json!({
        "id":"no-course", "termId":"2026-1Q", "title":"Unreadable course",
        "meetings":[{"days":[1],"periods":[257,258],"startTime":"09:00","endTime":"10:00","room":""}]
    })));
    data["memberships"].as_array_mut().unwrap().push(stored(
        "memberships",
        json!({
            "id":"bad-member", "termId":"2026-1Q", "courseId":"bad-course",
            "status":"registered", "evidence":{"provider":"school"}
        }),
    ));
    data["memberships"].as_array_mut().unwrap().push(stored(
        "memberships",
        json!({
            "id":"no-member", "termId":"2026-1Q", "courseId":"no-course",
            "status":"registered", "evidence":{"provider":"school"}
        }),
    ));
    data["planItems"] = json!([{"id":"no-placement","courseId":"course"}]);
    data["intensiveSchedules"] = stored_rows(
        "intensiveSchedules",
        json!([{"id":"intensive","courseId":"course","from":"2026-04-13","to":"2026-04-15","days":[
            {"date":"2026-04-13","periods":[5,3]},{"date":"2026-04-15","periods":[1,2]}
        ]}]),
    );
    // Its readable day still has the class.
    assert_eq!(resolve_day_agenda(&data, "2026-1Q", "2026-04-15").len(), 1);
    let day = resolve_day_agenda(&data, "2026-1Q", "2026-04-13");
    assert_eq!(
        day.iter()
            .map(|block| block.id.as_str())
            .collect::<Vec<_>>(),
        ["course", "good"]
    );
    // The class stays as scheduled instead of disappearing: none of the
    // change holds, its other day and its mark included.
    assert!(resolve_day_agenda(&data, "2026-1Q", "2026-04-14").is_empty());
    assert_eq!(day[0].kind, OccurrenceKind::Course);
    assert_eq!(day[0].start_time, "08:50");
    assert_eq!(day[0].room, "M-101");
    assert_eq!(day[0].overridden, None);
    // A session record whose lesson cannot be read is left out of the day,
    // which keeps its class as scheduled, and named with the others.
    data["sessionRecords"] = json!([{"id":"backwards","courseId":"course",
        "target":{"slot":{"date":"2026-04-13","time":{"periods":[12,1]}},"added":false},
        "room":{"base":"M-101","mine":"Mine"}}]);
    assert_eq!(
        resolve_day_agenda(&data, "2026-1Q", "2026-04-13")[0].room,
        "M-101"
    );
    // Each bad record is named, a course meeting by its index and a row that
    // cannot be read by its own id.
    let problems = schedule_problems(&data);
    let problems: Vec<_> = problems
        .iter()
        .map(|problem| (problem.kind, problem.id.as_str()))
        .collect();
    assert_eq!(problems.len(), 7);
    for expected in [
        (ScheduleProblemKind::SessionRecord, "backwards"),
        (ScheduleProblemKind::ScheduleOverride, "descending"),
        (ScheduleProblemKind::ScheduleOverride, "wrapped"),
        (ScheduleProblemKind::CourseMeeting, "bad-course:0"),
        (ScheduleProblemKind::Course, "no-course"),
        (
            ScheduleProblemKind::IntensiveSchedule,
            "intensive:2026-04-13",
        ),
        (ScheduleProblemKind::Placement, "no-placement"),
    ] {
        assert!(problems.contains(&expected), "{expected:?}");
    }
    // A write is refused instead of taking a row it cannot read for none.
    let key = "course-weekly-0-2026-04-13";
    data["scheduleOverrides"] = json!([{"id":"unreadable","targetKey":key,"room":"Mine"}]);
    let school = SchoolReads::fixture(&data);
    assert!(marked_session_override(&data, &school, key, "quiz").is_err());
}

#[test]
fn overview_uses_live_terms_quarter_roster_and_static_department_name() {
    let mut data = workspace();
    data["selectedTerm"] = json!("2099-4Q");
    data["settings"]["departmentId"] = json!("cs");
    data["courses"].as_array_mut().unwrap().push(course(json!({
        "id":"future-course","termId":"2027-1Q","title":"Future","credits":2,
        "meetings":[]
    })));
    data["memberships"].as_array_mut().unwrap().push(stored("memberships", json!({
        "id":"future-membership","termId":"2027-1Q","courseId":"future-course","status":"registered"
    })));
    let view = overview(&data, "");
    assert_eq!(view.courses_term, "2026-1Q");
    assert_eq!(view.term, "2026-1Q");
    assert_eq!(view.today_term, "2026-1Q");
    assert!(!view.all_terms.contains(&"2099-4Q".to_string()));
    assert!(view.all_terms.contains(&"2027-1Q".to_string()));
    assert_eq!(view.enrolled_course_ids, vec!["course"]);
    assert_eq!(view.term_course_ids, vec!["course"]);
    assert_eq!(view.default_finder_keys, ["cs"]);
    let future = overview(&data, "2027-1Q");
    assert_eq!(future.courses_term, "2026-1Q");
    assert_eq!(future.term, "2027-1Q");
    assert_eq!(future.term_course_ids, vec!["future-course"]);

    // A course the person withdrew from leaves the timetable and the roster
    // alike, and one they still try out stays as a plan.
    assert_eq!(
        resolve_day_agenda(&data, "2026-1Q", "2026-04-13")[0].planned,
        None
    );
    data["memberships"][0]["status"] = json!("withdrawn");
    assert!(resolve_day_agenda(&data, "2026-1Q", "2026-04-13").is_empty());
    assert!(overview(&data, "2026-1Q").enrolled_course_ids.is_empty());
    // Nor does its exam come back when the feed names the course itself.
    let mut exam = timetable_row("final", "exam", "2026-04-13", [3, 4]);
    exam["courseId"] = json!("course");
    data["exams"] = json!([exam]);
    let linked = |data: &Value| {
        let views = exam_views(data, &SchoolReads::fixture(data), "2026-1Q");
        views[0].course_id.clone()
    };
    assert_eq!(linked(&data), None);
    data["memberships"][0]["status"] = json!("registered");
    assert_eq!(linked(&data).as_deref(), Some("course"));
    data["memberships"][0]["status"] = json!("withdrawn");
    data["exams"] = json!([]);
    data["planItems"] = stored_rows(
        "planItems",
        json!([{"id":"plan","termId":"2026-1Q","courseId":"course"}]),
    );
    assert_eq!(
        resolve_day_agenda(&data, "2026-1Q", "2026-04-13")[0].planned,
        Some(true)
    );
}

#[test]
fn advanced_calendar_and_course_rules_match_desktop_cases() {
    let mut data = workspace();
    let on = |data: &Value, date: &str| {
        occurrences_on_date(data, "2026-1Q", date, Default::default()).unwrap()
    };
    assert!(on(&data, "2026-04-06").is_empty());
    assert_eq!(on(&data, "2026-04-13").len(), 1);
    assert!(on(&data, "2026-06-08").is_empty());
    data["academicCalendar"][0]["teachingRanges"] = json!([
        {"start":"2026-04-07","end":"2026-04-14"},
        {"start":"2026-04-27","end":"2026-05-27"}
    ]);
    assert!(on(&data, "2026-04-20").is_empty());
    data["academicCalendar"][0]["teachingRanges"] =
        json!([{"start":"2026-04-07","end":"2026-05-27"}]);

    data["academicCalendar"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":"replacement","date":"2026-04-14","type":"replacement",
            "replacementDay":1,"label":{"ja":"月曜日の授業"}
        }));
    // Isct-Data words a replacement day in Japanese only; the label is made
    // from `replacementDay`, in the content language.
    assert_eq!(
        calendar::calendar_state(&data, "2026-04-14").unwrap()["label"],
        "Monday timetable"
    );
    data["settings"]["contentLanguage"] = json!("ja");
    assert_eq!(
        calendar::calendar_state(&data, "2026-04-14").unwrap()["label"],
        "月曜日の授業"
    );
    // A weekly event keeps its own weekday; only classes follow the
    // replacement day.
    data["events"] = stored_rows(
        "events",
        json!([{"id":"event","termId":"2026-1Q","days":[1],"title":"Personal","room":"","startTime":"09:00","endTime":"10:00"}]),
    );
    let replacement = on(&data, "2026-04-14");
    assert_eq!(
        replacement.iter().map(|row| row.kind).collect::<Vec<_>>(),
        vec![OccurrenceKind::Course]
    );
    // The day's own classes give way to the timetable that replaces them. A
    // replacement day outside the teaching weeks still teaches, and one that
    // names no weekday keeps its own.
    let mut tuesday = data.clone();
    tuesday["events"] = json!([]);
    tuesday["courses"][0]["meetings"][0]["days"] = json!([2]);
    assert!(on(&tuesday, "2026-04-14").is_empty());
    tuesday["academicCalendar"].as_array_mut().unwrap().extend([
        json!({"id":"late","date":"2026-06-01","type":"replacement","replacementDay":2}),
        json!({"id":"unnamed","date":"2026-05-12","type":"replacement"}),
    ]);
    assert_eq!(on(&tuesday, "2026-06-01").len(), 1);
    assert_eq!(on(&tuesday, "2026-05-12").len(), 1);
    data["exceptions"] =
        json!([{"id":"manual","date":"2026-04-14","type":"no-class","label":"Override"}]);
    // A personal exception keeps the label the person typed.
    assert_eq!(
        calendar::calendar_state(&data, "2026-04-14").unwrap()["label"],
        "Override"
    );
    assert!(on(&data, "2026-04-14").is_empty());

    data["academicCalendar"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":"missing","date":"2026-04-13","type":"holiday","label":{"en":"Old"},
            "missingSince":"2026-04-01T00:00:00Z"
        }));
    assert!(on(&data, "2026-04-13")
        .iter()
        .any(|row| row.kind == OccurrenceKind::Course));

    data["events"] = json!([]);
    data["courses"][0]["meetings"] = meetings(json!([]));
    data["intensiveSchedules"] = stored_rows(
        "intensiveSchedules",
        json!([{
            "id":"intensive","courseId":"course","from":"2026-04-12","to":"2026-04-14",
            "periods":[1,2],"days":[{"date":"2026-04-12","periods":[3,4]},{"date":"2026-04-14","periods":null}]
        }]),
    );
    data["academicCalendar"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":"intensive-holiday","date":"2026-04-12","type":"holiday","label":{"en":"Off"}
        }));
    assert_eq!(on(&data, "2026-04-12")[0].start_time, "10:45");
    assert!(on(&data, "2026-04-13").is_empty());
    assert!(on(&data, "2026-04-14").is_empty());
    // An intensive range or period pair out of order, or periods outside
    // the table, is refused rather than read.
    let periods = default_teaching_periods();
    assert!(intensive_days(&periods, "2026-04-14", "2026-04-12", [3, 4]).is_err());
    assert!(intensive_days(&periods, "2026-04-01", "2026-04-02", [0, 10]).is_err());
    assert!(intensive_days(&periods, "2026-04-01", "2026-04-02", [4, 3]).is_err());

    // The days the person adds and an intensive course's days take place
    // whatever the calendar says: on a Sunday holiday, on a day without
    // classes and after the teaching weeks. An added day meets at the time of
    // its weekday's meeting, else of the first one, and only where the weekly
    // class does not run already.
    data["courses"][0]["meetings"] = meetings(json!([
        {"days":[1],"periods":[1,2],"room":"M-101"}, {"days":[2],"periods":[5,6],"room":"M-102"}
    ]));
    data["courses"][0]["overrides"] =
        json!({"extraClasses":["2026-04-12","2026-04-13","2026-04-14","2026-06-02"]});
    data["intensiveSchedules"][0]["to"] = json!("2026-06-03");
    data["intensiveSchedules"][0]["days"]
        .as_array_mut()
        .unwrap()
        .push(json!({"date":"2026-06-03","periods":[3,4]}));
    // Each read converts what the old format holds then, as the store does
    // when such a copy arrives.
    let shown = |data: &Value, date: &str| {
        let mut data = data.clone();
        convert(&mut data);
        on(&data, date)
            .into_iter()
            .map(|row| (row.key, row.start_time))
            .collect::<Vec<_>>()
    };
    let block = |key: &str, start: &str| (key.to_owned(), start.to_owned());
    assert_eq!(
        shown(&data, "2026-04-12"),
        [
            block("course-extra-0850-1030-2026-04-12", "08:50"),
            block("intensive-2026-04-12", "10:45"),
        ]
    );
    assert_eq!(
        shown(&data, "2026-04-13"),
        [block("course-weekly-0850-1030-2026-04-13", "08:50")]
    );
    // A date added on a day the calendar cancelled the class marks that
    // session as running (slotledger `j3nsh5`).
    for date in ["2026-04-14", "2026-06-02"] {
        let running = [block(&format!("course-weekly-1330-1510-{date}"), "13:30")];
        assert_eq!(shown(&data, date), running);
    }
    assert_eq!(
        shown(&data, "2026-06-03"),
        [block("intensive-2026-06-03", "10:45")]
    );
    // Moving the cancelled weekly class away leaves the date added over it as
    // a class of its own. Moving the added date moves the one session the
    // two make (kgtded), and the cancelled class goes with it.
    data["intensiveSchedules"][0]["days"][1]["periods"] = json!([9, 10]);
    for (moved, stays) in [("weekly-1", Some("extra-1330-1510")), ("extra", None)] {
        let key = format!("course-{moved}-2026-04-14");
        data["scheduleOverrides"] = stored_rows(
            "scheduleOverrides",
            json!([{"id":"move","targetKey":key,"date":"2026-04-16","hidden":false}]),
        );
        // Either way the moved lesson is the weekly session the date was
        // added over, under its key.
        assert_eq!(
            shown(&data, "2026-04-16"),
            [block("course-weekly-1330-1510-2026-04-14", "13:30")]
        );
        let mut converted = data.clone();
        convert(&mut converted);
        let left: Vec<_> = days_between(&converted, "2026-04-14", "2026-04-14")[0]
            .occurrences
            .iter()
            .map(|row| row.key.clone())
            .collect();
        let mut expected: Vec<String> = stays
            .map(|stays| format!("course-{stays}-2026-04-14"))
            .into_iter()
            .collect();
        expected.push("intensive-2026-04-14".to_owned());
        assert_eq!(left, expected);
    }
    // Once the weekly class is moved off its day, a day added there is the
    // day's class.
    data["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([{"id":"move","targetKey":"course-weekly-0-2026-04-13","date":"2026-04-16","hidden":false}]),
    );
    assert_eq!(
        shown(&data, "2026-04-13"),
        [block("course-extra-0850-1030-2026-04-13", "08:50")]
    );
    data["scheduleOverrides"] = json!([]);

    data["intensiveSchedules"] = json!([]);
    data["courses"][0]["meetings"] = meetings(
        json!([{"days":[1],"startTime":"08:50","endTime":"10:30","room":"M-101","validFrom":"2026-04-20","validTo":"2026-04-27"}]),
    );
    data["courses"][0]["overrides"] = json!({});
    assert!(on(&data, "2026-04-13").is_empty());
    assert_eq!(on(&data, "2026-04-20").len(), 1);
    assert!(on(&data, "2026-05-11").is_empty());
}

#[test]
fn exams_and_single_occurrence_overrides_preserve_identity_and_conflicts() {
    let mut data = workspace();
    data["courses"][0]["meetings"][0]["days"] = json!([2]);
    data["exams"] = stored_rows(
        "exams",
        json!([{"id":"exam","academicYear":2026,"level":"undergraduate","quarter":"1Q","courseCode":"CSC.T241","date":"2026-04-13","label":{"ja":"試験"},"periods":[3,4],"room":{"ja":"W9-101"},"rooms":[],"status":"scheduled","sourceIds":["notice"],"sourcePages":[1]}]),
    );
    let rows = resolve_day_agenda(&data, "2026-1Q", "2026-04-13");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, OccurrenceKind::Exam);
    assert_eq!(rows[0].course_id.as_deref(), Some("course"));
    assert_eq!(rows[0].start_time, "10:45");
    assert_eq!(rows[0].room, "W9-101");
    // A recorded base no rule can read is not taken for none: writing today's
    // timetable over it would hide what the person corrected.
    // Neither is a change that misses anything else.
    let mut unreadable = data.clone();
    for change in [
        json!({"date":"2026-04-14","hidden":false,"base":{"date":"2026-04-10"}}),
        json!({"date":"2026-04-14"}),
    ] {
        let mut row = json!({"id":"o","targetKey":"exam","targetKind":"exam"});
        merge_object(&mut row, change);
        unreadable["scheduleOverrides"] = json!([row]);
        let school = SchoolReads::fixture(&unreadable);
        assert!(marked_session_override(&unreadable, &school, "exam", "quiz").is_err());
        assert!(linked_exam_override(&unreadable, &school, "exam", None).is_err());
    }

    data["exams"][0]["periods"] = json!([1, 2]);
    data["events"] = stored_rows(
        "events",
        json!([{"id":"event","termId":"2026-1Q","title":"Interview","days":[1],"room":"Online","startTime":"08:50","endTime":"10:30"}]),
    );
    let rows = resolve_day_agenda(&data, "2026-1Q", "2026-04-13");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows.iter()
            .find(|row| row.kind == OccurrenceKind::Exam)
            .unwrap()
            .conflict_with
            .clone(),
        Some(vec!["Interview".to_string()])
    );
    // Overlapping blocks share the grid side by side, the exam drawn last.
    let lanes: Vec<_> = rows
        .iter()
        .map(|row| row.grid.as_ref().map(|slot| (slot.lane, slot.lanes)))
        .collect();
    assert_eq!(lanes, [Some((0, 2)), Some((1, 2))]);

    // An exam timed inside periods fills the periods it touches and keeps
    // its own times for the label.
    data["exams"][0]["periods"] = Value::Null;
    data["exams"][0]["startTime"] = json!("09:30");
    data["exams"][0]["endTime"] = json!("10:20");
    data["events"] = json!([]);
    let rows = resolve_day_agenda(&data, "2026-1Q", "2026-04-13");
    assert_eq!(rows[0].start_time, "09:30");
    assert_eq!(
        rows[0].grid,
        Some(GridSlot {
            start_time: "08:50".into(),
            end_time: "10:30".into(),
            lane: 0,
            lanes: 1,
        })
    );

    data["exams"] = json!([]);
    data["courses"][0]["meetings"][0]["days"] = json!([1]);
    data["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([{"id":"override","targetKey":"course-weekly-0-2026-04-13","targetKind":"course","date":"2026-04-14","periods":[5,6],"room":"Moved","hidden":false}]),
    );
    let unconverted = data.clone();
    convert(&mut data);
    assert!(resolve_day_agenda(&data, "2026-1Q", "2026-04-13").is_empty());
    let moved = resolve_day_agenda(&data, "2026-1Q", "2026-04-14");
    assert_eq!(moved[0].room, "Moved");
    assert_eq!(moved[0].start_time, "13:30");
    assert_eq!(moved[0].overridden, Some(true));

    // A range reads only the years it reaches, yet a class moved into it
    // from an earlier year still shows there.
    let mut later = unconverted;
    later["scheduleOverrides"][0]["date"] = json!("2027-04-13");
    convert(&mut later);
    let next_year = calendar_between(
        &later,
        &SchoolReads::fixture(&later),
        "2027-04-12",
        "2027-04-18",
    )
    .unwrap();
    let shown: Vec<_> = next_year
        .iter()
        .flat_map(|day| {
            day.occurrences
                .iter()
                .map(|block| (day.date.as_str(), block.room.as_str()))
        })
        .collect();
    assert_eq!(shown, [("2027-04-13", "Moved")]);

    // Classes moved to one day come in the order of their keys, so what they
    // clash with names them in the same order on every read. Each takes its
    // own quarter hour: one course has one session in a slot.
    let mut rows = Vec::new();
    let mut moves = Vec::new();
    let quarters = [
        "08:50", "09:05", "09:20", "09:35", "09:50", "10:05", "10:20",
    ];
    for index in 0..6 {
        let first = 2 * index + 1;
        rows.push(json!({"days":[1],"periods":[first, first + 1],"room":format!("M-10{index}")}));
        moves.push(json!({"id":format!("move-{index}"),"targetKey":format!("course-weekly-{index}-2026-04-13"),"targetKind":"course","date":"2026-04-14","startTime":quarters[index],"endTime":quarters[index + 1],"title":format!("Class {index}"),"hidden":false}));
    }
    moves.reverse();
    data["courses"][0]["meetings"] = meetings(json!(rows));
    data["scheduleOverrides"] = stored_rows("scheduleOverrides", json!(moves));
    data["sessionRecords"] = json!([]);
    convert(&mut data);
    data["events"] = stored_rows(
        "events",
        json!([{"id":"event","termId":"2026-1Q","title":"Interview","days":[2],"room":"Online","startTime":"08:50","endTime":"10:30"}]),
    );
    let day = resolve_day_agenda(&data, "2026-1Q", "2026-04-14");
    let interview = day.iter().find(|row| row.id == "event").unwrap();
    assert_eq!(
        interview.conflict_with.as_deref().unwrap(),
        (0..6)
            .map(|index| format!("Class {index}"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn ics_and_cancelled_context_cover_desktop_boundaries() {
    let mut data = workspace();
    data["events"] = stored_rows(
        "events",
        json!([{"id":"seminar","termId":"2026-1Q","days":[1],"title":"Weekly seminar","room":"","startTime":"18:00","endTime":"19:00"}]),
    );
    data["academicCalendar"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"off","date":"2026-04-13","type":"holiday","label":{"en":"Off"}}));
    let standard = export_quarter_ics(
        &data,
        &SchoolReads::fixture(&data),
        "2026-1Q",
        CalendarExportScope::Courses,
        DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z").unwrap(),
    )
    .unwrap();
    let expanded = export_quarter_ics(
        &data,
        &SchoolReads::fixture(&data),
        "2026-1Q",
        CalendarExportScope::CoursesAndEvents,
        DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z").unwrap(),
    )
    .unwrap();
    assert!(!standard.contains("SUMMARY:Weekly seminar"));
    // Every Monday of the quarter, the holiday included.
    assert!(expanded.contains("UID:seminar-2026-04-13@isctcompanion.local"));
    assert!(expanded.contains("UID:seminar-2026-04-20@isctcompanion.local"));

    data["events"] = stored_rows(
        "events",
        json!([{"id":"personal","termId":"2026-1Q","title":"Personal","days":[1],"room":"","startTime":"09:00","endTime":"10:00"}]),
    );
    for kind in ["holiday", "no-class", "break"] {
        data["academicCalendar"]
            .as_array_mut()
            .unwrap()
            .retain(|row| row.get("id") != Some(&json!("off")));
        data["academicCalendar"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"off","date":"2026-04-13","type":kind,"label":{"en":"Off"}}));
        let rows = occurrences_on_date(
            &data,
            "2026-1Q",
            "2026-04-13",
            AgendaOptions {
                include_cancelled_courses: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(rows
            .iter()
            .any(|row| row.kind == OccurrenceKind::Course && row.cancelled == Some(true)));
        let personal = rows.iter().find(|row| row.id == "personal").unwrap();
        assert_eq!(personal.cancelled, None);
        assert!(rows.iter().all(|row| row.conflict != Some(true)));
    }
}

#[test]
fn timestamps_reject_locale_and_relaxed_rfc3339_forms() {
    assert!(parse_timestamp("2026-04-13T08:40:00Z").is_ok());
    assert!(parse_timestamp("2026-04-13 08:40:00Z").is_err());
    assert!(parse_timestamp("2026-04-13t08:40:00z").is_err());
    assert!(parse_timestamp("04/13/2026 08:40").is_err());
}

#[test]
fn academic_year_credits_and_colors_preserve_source_semantics() {
    let mut data = workspace();
    data["academicCalendar"] = json!([
        {"id":"start","academicYear":2026,"quarter":"3Q","date":"2026-09-28","type":"quarter-start","label":{"en":"3Q starts"}},
        {"id":"end","academicYear":2026,"quarter":"3Q","date":"2026-12-02","type":"quarter-end","label":{"en":"3Q ends"}},
        {"id":"festival","academicYear":2026,"date":"2026-10-09","type":"no-class","label":{"en":"Campus Festival"}},
        {"id":"replacement","academicYear":2026,"date":"2026-10-15","type":"replacement","replacementDay":1,"label":{"en":"Monday classes"}},
        {"id":"missing","academicYear":2026,"date":"2026-11-03","type":"no-class","label":{"en":"Missing"},"missingSince":"2026-10-05T00:00:00Z"}
    ]);
    data["exceptions"] = json!([
        {"id":"own-1","date":"2026-10-15","type":"no-class","label":"Lab trip"},
        {"id":"own-2","date":"2027-01-05","type":"break","label":"Winter break"}
    ]);
    let view = academic_year_calendar(&data, 2026).unwrap();
    assert!(view.published);
    let serialized = serde_json::to_value(&view).unwrap();
    assert_eq!(serialized["days"][0]["origin"], "official");
    assert_eq!(serialized["days"][1]["origin"], "changed");
    assert_eq!(serialized["days"][1]["official"]["replacementDay"], 1);
    assert_eq!(serialized["days"][2]["origin"], "own");
    assert_eq!(serialized["quarters"][0]["origin"], "official");
    data["academicProfile"]["years"] = json!([{"academicYear":2026,"quarterStarts":{"1Q":"2026-04-07","2Q":"2026-06-10","3Q":"2026-10-01","4Q":"2026-12-10"}}]);
    let owned = serde_json::to_value(academic_year_calendar(&data, 2026).unwrap()).unwrap();
    assert_eq!(owned["quarters"][2]["origin"], "own");
    assert_eq!(owned["quarters"][2]["from"], "2026-10-01");
    let unpublished = academic_year_calendar(&data, 2027).unwrap();
    assert!(!unpublished.published);

    let rows = json!([
      {"kind":"declared","offeringId":"202636840","quarters":[3],"effectiveCredits":2},
      {"kind":"declared","offeringId":"202637648","quarters":[3,4],"effectiveCredits":2},
      {"kind":"declared","offeringId":"202600702","quarters":[3],"effectiveCredits":0.5},
      {"kind":"declared","offeringId":"202602427","quarters":[3],"effectiveCredits":2,"deletedAt":"x"}
    ]);
    assert_eq!(
        declared_term_credits(rows.as_array().unwrap(), "2026-3Q").unwrap(),
        Some(3.5)
    );
    assert_eq!(
        declared_term_credits(rows.as_array().unwrap(), "2025-3Q").unwrap(),
        None
    );
    // Declared credits are shared across every quarter the offering names.
    let pair = json!([
      {"kind":"declared","offeringId":"202600001","quarters":[1,2],"effectiveCredits":2.0},
      {"kind":"declared","offeringId":"202600002","quarters":[1],"effectiveCredits":1.5}
    ]);
    assert_eq!(
        declared_term_credits(pair.as_array().unwrap(), "2026-1Q").unwrap(),
        Some(2.5)
    );
    assert_eq!(
        declared_term_credits(pair.as_array().unwrap(), "2026-3Q").unwrap(),
        None
    );
    assert_eq!(
        display_color(
            &json!({"id":"c","code":"CSC.T262","color":"#526e91","overrides":{"color":"#806a9d"}})
        ),
        "#806a9d"
    );
    // Class suffixes and year brackets name the same course, so they share a color.
    assert_eq!(
        display_color(&json!({"id":"x","code":"CSC.T241-01","color":"#526e91"})),
        display_color(&json!({"id":"other","code":"CSC.T241[2027]","color":"#556b8d"}))
    );
    let colors: [String; 5] = [
        "CSC.T262",
        "CSC.T273",
        "CSC.T252",
        "LAH.T319",
        "LAW.W221-12",
    ]
    .map(|code| display_color(&json!({"id":code,"code":code,"color":"#526e91"})));
    assert!(
        colors
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            > 2
    );
    for code in ["-manual", "[manual"] {
        assert_eq!(
            display_color(&json!({"id":"stable-id","code":code,"color":"#526e91"})),
            display_color(&json!({"id":"stable-id","code":"","color":"#526e91"}))
        );
    }
}

fn due_plan(data: &Value, now: &str) -> NotificationPlan {
    let through = DateTime::parse_from_rfc3339(now).unwrap();
    notification_plan(
        data,
        &SchoolReads::fixture(data),
        through - chrono::Duration::minutes(5),
        through,
    )
    .unwrap()
}

#[test]
fn class_reminders_preserve_lead_grace_calendar_and_toggle_policy() {
    let mut data = workspace();
    assert!(due_plan(&data, "2026-04-13T08:39:00+09:00")
        .items
        .is_empty());
    let reminder = due_plan(&data, "2026-04-13T08:40:30+09:00")
        .items
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(reminder.title, "授業, A; B");
    assert!(reminder.body.contains("M-101"));
    assert!(due_plan(&data, "2026-04-13T08:46:00+09:00")
        .items
        .is_empty());

    data["settings"]["notifications"]["classLeadMinutes"] = json!(30);
    assert_eq!(due_plan(&data, "2026-04-13T08:20:00+09:00").items.len(), 1);
    data["exceptions"] = json!([
        {"id":"off","date":"2026-04-13","type":"no-class","label":"Off"},
        {"id":"monday-on-wednesday","date":"2026-04-15","type":"replacement","replacementDay":1,"label":"Monday classes"}
    ]);
    assert!(due_plan(&data, "2026-04-13T08:20:00+09:00")
        .items
        .is_empty());
    assert_eq!(due_plan(&data, "2026-04-15T08:20:00+09:00").items.len(), 1);
    data["settings"]["notifications"]["classes"] = json!(false);
    assert!(due_plan(&data, "2026-04-15T08:20:00+09:00")
        .items
        .is_empty());
}

#[test]
fn assignment_reminders_preserve_leads_and_open_work_filter() {
    let mut data = workspace();
    data["assignments"] = stored_rows(
        "assignments",
        json!([{
            "id":"assignment","courseId":"course","title":"Local report",
            "dueAt":"2026-04-14T23:59:00+09:00"
        }]),
    );
    // The person's own name for the course, over the school's (`names`).
    data["courses"][0]["title"] = json!("Compilers");
    data["courses"][0]["names"] =
        json!({"title":{"ja":"授業","en":"School name"},"instructor":{"ja":"","en":""}});
    let key = |lead: i64| format!("assignment:assignment:{lead}");
    let first = &due_plan(&data, "2026-04-13T23:59:00+09:00").items[0];
    assert_eq!(first.key, key(DEFAULT_ASSIGNMENT_LEADS[0]));
    assert!(first.body.ends_with(" · Compilers"), "{}", first.body);
    assert_eq!(
        due_plan(&data, "2026-04-14T22:59:30+09:00").items[0].key,
        key(DEFAULT_ASSIGNMENT_LEADS[1])
    );

    data["assignments"] = stored_rows(
        "assignments",
        json!([
            {"id":"done","courseId":"course","title":"Done","dueAt":"2026-04-14T23:59:00+09:00","submission":"submitted"},
            {"id":"hidden","courseId":"course","title":"Hidden","dueAt":"2026-04-14T23:59:00+09:00","hidden":true},
            {"id":"undated","courseId":"course","title":"Undated","dueAt":null}
        ]),
    );
    assert!(due_plan(&data, "2026-04-13T23:59:00+09:00")
        .items
        .is_empty());
}

#[test]
fn deadline_display_truncates_adjacent_units_and_changes_at_the_projected_instant() {
    use CountdownUnit::*;
    let due: DateTime<FixedOffset> = "2026-04-14T00:00:00+09:00".parse().unwrap();
    for (seconds, expected) in [
        (59, vec![(Seconds, 59)]),
        (60, vec![(Minutes, 1)]),
        (61, vec![(Minutes, 1), (Seconds, 1)]),
        (3660, vec![(Hours, 1), (Minutes, 1)]),
        (3630, vec![(Hours, 1)]),
        (86_400 + 5 * 60, vec![(Days, 1)]),
        (86_400, vec![(Days, 1)]),
        (259_200, vec![(Days, 3)]),
    ] {
        for elapsed in [false, true] {
            let delta = chrono::Duration::seconds(seconds);
            let at = if elapsed { due + delta } else { due - delta };
            let view = deadline_view(due, at);
            let parts = |view: &TaskDeadlineView| {
                view.units
                    .iter()
                    .map(|unit| (unit.unit, unit.count))
                    .collect::<Vec<_>>()
            };
            assert_eq!(parts(&view), expected);
            assert_eq!(view.countdown_tone == "past", elapsed);
            let next = view
                .next_change_at
                .as_ref()
                .unwrap()
                .parse::<DateTime<FixedOffset>>()
                .unwrap();
            assert!(next > at);
            assert_eq!(
                parts(&deadline_view(
                    due,
                    next - chrono::Duration::milliseconds(1)
                )),
                expected
            );
            assert_ne!(parts(&deadline_view(due, next)), expected);
        }
    }
    let remaining = deadline_view(due, due - chrono::Duration::milliseconds(1));
    assert_eq!(remaining.state, DeadlineState::Remaining);
    assert_eq!(
        remaining
            .next_change_at
            .unwrap()
            .parse::<DateTime<FixedOffset>>()
            .unwrap(),
        due
    );
    let exact = deadline_view(due, due);
    assert_eq!(
        (exact.state, exact.countdown_tone.as_str()),
        (DeadlineState::Overdue, "past")
    );
    assert_eq!(
        exact.units,
        [CountdownComponent {
            unit: Seconds,
            count: 0
        }]
    );
    assert_eq!(
        deadline_view(due, due + chrono::Duration::seconds(1)).units,
        [CountdownComponent {
            unit: Seconds,
            count: 1
        }]
    );
}

fn assignment_ids(rows: &[DeadlineItem]) -> Vec<&str> {
    rows.iter().map(|row| row.assignment_id.as_str()).collect()
}

#[test]
fn upcoming_work_is_grouped_by_calendar_day_in_japan() {
    let mut data = workspace();
    data["assignments"] = stored_rows(
        "assignments",
        json!([
            {"id":"midnight","courseId":"course","title":"Closes tonight","dueAt":"2026-04-19T00:00:00+09:00"},
            {"id":"sunday","courseId":"course","title":"Sunday","dueAt":"2026-04-19T12:00:00+09:00"},
            {"id":"utc","courseId":"course","title":"Monday in Japan","dueAt":"2026-04-19T16:00:00Z"},
            {"id":"next-sunday","courseId":"course","title":"Next Sunday","dueAt":"2026-04-26T23:59:00+09:00"},
            {"id":"far","courseId":"course","title":"Far","dueAt":"2026-04-27T09:00:00+09:00"}
        ]),
    );
    // Saturday night: a deadline at midnight closes today, Sunday is
    // tomorrow (so nothing is left of this week), and next week runs
    // Monday to Sunday by the Japanese calendar, whatever the stored offset.
    let now = DateTime::parse_from_rfc3339("2026-04-18T23:30:00+09:00").unwrap();
    let view = task_view(&data, now).unwrap();
    assert_eq!(view.today.due_today_ids, vec!["midnight"]);
    assert_eq!(view.today.due_tomorrow_ids, vec!["sunday"]);
    assert!(view.today.due_this_week_ids.is_empty());
    assert_eq!(view.today.due_next_week_ids, vec!["utc", "next-sunday"]);
    assert_eq!(view.today.later_ids, vec!["far"]);
    // Groups move at Japanese midnight, so Core wakes the shells then.
    assert_eq!(
        next_assignment_boundary(&data, now),
        Some(DateTime::parse_from_rfc3339("2026-04-19T00:00:00+09:00").unwrap())
    );
    let monday = DateTime::parse_from_rfc3339("2026-04-20T00:30:00+09:00").unwrap();
    let view = task_view(&data, monday).unwrap();
    assert_eq!(view.today.due_today_ids, vec!["utc"]);
    assert_eq!(view.today.due_this_week_ids, vec!["next-sunday"]);
    assert_eq!(view.today.due_next_week_ids, vec!["far"]);
}

#[test]
fn task_view_strictly_classifies_today_and_lecture_work() {
    let mut data = workspace();
    data["assignments"] = stored_rows(
        "assignments",
        json!([
            {"id":"soon","courseId":"course","title":"Soon","dueAt":"2026-04-13T10:00:00+09:00"},
            {"id":"later","courseId":"course","title":"Later","dueAt":"2026-04-22T10:00:00+09:00","pinned":true},
            {"id":"past","courseId":"course","title":"Past","dueAt":"2026-04-12T10:00:00+09:00","pinned":true},
            {"id":"past-done","courseId":"course","title":"Past done","dueAt":"2026-04-11T10:00:00+09:00","submission":"graded","pinned":true},
            {"id":"missed","courseId":"course","title":"Missed","dueAt":"2026-04-10T10:00:00+09:00","acceptsSubmission":true},
            {"id":"old","courseId":"course","title":"Old","dueAt":"2026-03-20T10:00:00+09:00","submission":"submitted"},
            {"id":"orphan","courseId":"gone","title":"Unlinked","dueAt":"2026-04-12T12:00:00+09:00"},
            {"id":"done","courseId":"course","title":"Done","dueAt":"2026-04-14T10:00:00+09:00","submission":"submitted"},
            {"id":"undated-done","courseId":"course","title":"Graded without date","dueAt":null,"submission":"graded"},
            {"id":"hidden","courseId":"course","title":"Hidden","dueAt":null,"hidden":true},
            {"id":"invalid","courseId":"course","title":"Invalid","dueAt":"yesterday"},
            {"id":"undated","courseId":"course","title":"Undated","dueAt":null},
            {"id":"lms-done","courseId":"course","title":"LMS done","dueAt":"2026-04-15T10:00:00+09:00","submissionStatus":"submitted"},
            {"id":"graded","courseId":"course","title":"Graded","dueAt":"2026-04-01T10:00:00+09:00","submission":"graded","deletedAt":"2026-04-02T00:00:00Z"}
        ]),
    );
    for row in data["assignments"].as_array_mut().unwrap() {
        if row["id"] != "undated" {
            row["sourceUrl"] = json!("https://lms.s.isct.ac.jp/2026/mod/assign/view.php?id=7");
        }
    }
    let now = DateTime::parse_from_rfc3339("2026-04-13T08:00:00+09:00").unwrap();
    let view = task_view(&data, now).unwrap();
    assert_eq!(view.pending_ids, vec!["soon", "later"]);
    // Today: open work, pinned work until it is submitted (even overdue),
    // and the last week's misses, including unlinked work.
    assert_eq!(view.today.pinned_ids, vec!["past", "later"]);
    assert_eq!(view.today.due_today_ids, vec!["soon"]);
    assert!(view.today.due_this_week_ids.is_empty() && view.today.later_ids.is_empty());
    assert!(view.today.undated_ids.is_empty());
    assert_eq!(view.today.past_recent_ids, vec!["orphan", "missed"]);
    assert!(view.today.past_earlier_ids.is_empty() && view.today.hidden_ids.is_empty());
    // The full archive includes every state and folds past work older than two weeks.
    assert_eq!(view.record.pinned_ids, vec!["later"]);
    assert_eq!(view.record.due_today_ids, vec!["soon"]);
    assert_eq!(view.record.due_tomorrow_ids, vec!["done"]);
    assert_eq!(view.record.due_this_week_ids, vec!["lms-done"]);
    assert_eq!(
        view.record.undated_ids,
        vec!["undated-done", "invalid", "undated"]
    );
    assert_eq!(
        view.record.past_recent_ids,
        vec!["orphan", "past", "past-done", "missed"]
    );
    assert_eq!(view.record.past_earlier_ids, vec!["old"]);
    assert_eq!(view.record.hidden_ids, vec!["hidden"]);
    assert!(!view.deadlines.contains_key("undated-done"));
    // One submitted rule for every shell, including the LMS status field.
    assert_eq!(
        view.states
            .iter()
            .filter_map(|(id, state)| state.is_submitted().then_some(id.as_str()))
            .collect::<Vec<_>>(),
        vec!["done", "lms-done", "old", "past-done", "undated-done"]
    );
    for (id, state, availability) in [
        (
            "soon",
            AssignmentState::Open,
            HandInAvailability::PrepareDraft,
        ),
        ("past", AssignmentState::Closed, HandInAvailability::OpenLms),
        (
            "missed",
            AssignmentState::Overdue,
            HandInAvailability::PrepareDraft,
        ),
        (
            "lms-done",
            AssignmentState::Submitted,
            HandInAvailability::OpenLms,
        ),
        (
            "past-done",
            AssignmentState::Graded,
            HandInAvailability::OpenLms,
        ),
        (
            "undated",
            AssignmentState::Open,
            HandInAvailability::Unavailable,
        ),
    ] {
        let row = rows::shown(&data, id).unwrap();
        let item = deadline_item(&data, &row, now);
        let detail = assignment_detail(&data, id, now).unwrap();
        assert_eq!(view.states[id], state);
        assert_eq!(view.hand_in_availability[id], availability);
        assert_eq!(
            (item.state, item.hand_in_availability),
            (state, availability)
        );
        assert_eq!(
            (detail.state, detail.hand_in_availability),
            (state, availability)
        );
    }
    // On the phones Today reads the default board even if the selected timetable
    // still points at last quarter. A new quarter cannot dismiss a deadline.
    data["courses"]
        .as_array_mut()
        .unwrap()
        .push(course(json!({"id":"next","termId":"2026-2Q"})));
    data["assignments"].as_array_mut().unwrap().push(stored(
        "assignments",
        json!({
            "id": "next-report", "courseId": "next", "title": "Field report",
            "dueAt": "2026-04-14T12:00:00+09:00", "sourceUrl": "https://lms.s.isct.ac.jp/"
        }),
    ));
    let board = |data: &Value| assignment_board(data, now, None).unwrap();
    let before = board(&data);
    assert!(assignment_ids(&before.today.due_tomorrow).contains(&"next-report"));
    assert_eq!(assignment_ids(&before.hand_in.due_today), ["soon"]);
    assert!(!assignment_ids(&before.hand_in.undated).contains(&"undated"));
    data["currentTerm"] = json!("2026-2Q");
    let next = board(&data);
    assert_eq!(assignment_ids(&next.today.due_today), ["soon"]);
    assert_eq!(assignment_ids(&next.today.due_tomorrow), ["next-report"]);
    assert_eq!(assignment_ids(&next.hand_in.due_tomorrow), ["next-report"]);
    let current = assignment_board(&data, now, Some("2026-2Q".into())).unwrap();
    assert_eq!(
        assignment_ids(&current.record.due_tomorrow),
        ["next-report"]
    );
    let school = SchoolReads::fixture(&data);
    let search = |term, query| lecture_search(&data, &school, term, query).assignment_ids;
    assert_eq!(search(Some("2026-2Q"), "Field report"), ["next-report"]);
    assert!(search(Some("2026-1Q"), "Field report").is_empty());
    assert_eq!(search(None, "Unlinked"), ["orphan"]);
    assert!(search(Some("2026-2Q"), "Unlinked").is_empty());
    let report = data["assignments"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| row["id"] == "soon")
        .unwrap();
    data["assignments"][report]["hidden"] = json!(true);
    let hidden = board(&data);
    assert!(!assignment_ids(&hidden.today.due_today).contains(&"soon"));
    assert!(assignment_ids(&hidden.record.hidden).contains(&"soon"));
    data["assignments"][report]["hidden"] = json!(false);
    assert!(assignment_ids(&board(&data).today.due_today).contains(&"soon"));
    data["assignments"][report]["pinned"] = json!(true);
    let after = now + chrono::Duration::days(15);
    assert!(
        assignment_ids(&assignment_board(&data, after, None).unwrap().today.pinned)
            .contains(&"soon")
    );
    data["assignments"][report]["pinned"] = json!(false);
    let unpinned = assignment_board(&data, after, None).unwrap();
    assert!(!unpinned
        .today
        .into_open()
        .any(|row| row.assignment_id == "soon"));
    data["assignments"][report]["pinned"] = json!(true);
    data["assignments"][report]["submission"] = json!("submitted");
    assert!(
        !assignment_ids(&assignment_board(&data, after, None).unwrap().today.pinned)
            .contains(&"soon")
    );
    let original = assignment_board(&data, after, Some("2026-1Q".into())).unwrap();
    assert!(original
        .record
        .past_recent
        .iter()
        .any(|row| row.assignment_id == "soon" && row.submitted));
    assert_eq!(view.nearest_by_course["course"], "soon");
    assert_eq!(
        view.deadlines["soon"].units,
        [CountdownComponent {
            unit: CountdownUnit::Hours,
            count: 2
        }]
    );
    assert!(!view.deadlines.contains_key("invalid"));
}

/// A 3Q–4Q course added in 3Q: one course row (termId 3Q) with a plan item in
/// each quarter, while the calendar has moved on to 4Q.
pub(crate) fn multi_quarter_workspace() -> Value {
    let mut data = workspace();
    data["currentTerm"] = json!("2026-4Q");
    data["selectedTerm"] = json!("2026-3Q");
    data["courses"] = courses(
        json!([{"id":"multi","termId":"2026-3Q","title":"Long Course","code":"MTH.B301","color":"#526e91",
        "meetings":[{"days":[1],"periods":[1,2],"startTime":"08:50","endTime":"10:30","room":"W-1"}]}]),
    );
    data["memberships"] = json!([]);
    data["planItems"] = stored_rows(
        "planItems",
        json!([
            {"id":"plan-3q","termId":"2026-3Q","courseId":"multi","offeringId":"202630001","state":"planned"},
            {"id":"plan-4q","termId":"2026-4Q","courseId":"multi","offeringId":"202630001","state":"planned"}
        ]),
    );
    data["academicCalendar"] = json!([
        {"id":"q3s","academicYear":2026,"quarter":"3Q","date":"2026-10-01","type":"quarter-start","label":{"en":"3Q"}},
        {"id":"q3e","academicYear":2026,"quarter":"3Q","date":"2026-11-25","type":"quarter-end","label":{"en":"3Q end"}},
        {"id":"q4s","academicYear":2026,"quarter":"4Q","date":"2026-12-01","type":"quarter-start","label":{"en":"4Q"}},
        {"id":"q4e","academicYear":2026,"quarter":"4Q","date":"2027-02-05","type":"quarter-end","label":{"en":"4Q end"}}
    ]);
    data["assignments"] = stored_rows(
        "assignments",
        json!([{"id":"report","courseId":"multi","title":"Report","dueAt":"2026-12-10T23:59:00+09:00"}]),
    );
    data
}

#[test]
fn past_exam_courses_are_this_quarters_enrolled_courses_by_primary_code() {
    let mut data = multi_quarter_workspace();
    // Local timetable records as stored after editing or importing a course.
    // A syllabus code written PRIMARY(ALIAS) is looked up by its primary
    // code only (ScienceTokyoExam files the subject there); a lone code of
    // unknown standing stays.
    data["courses"] = courses(json!([
        {"id":"cross","termId":"2026-4Q","title":"Frontiers","code":"ＥＮＴ．Ｂ１０１（ＬＡＳ．Ｆ１０１）-02"},
        {"id":"alias-only","termId":"2026-4Q","title":"Creativity","code":"LAW.X376"},
        {"id":"manual","termId":"2026-4Q","title":"Independent Study","code":""},
        {"id":"withdrawn","termId":"2026-4Q","title":"Dropped","code":"CSC.T101"},
        {"id":"multi","termId":"2026-3Q","title":"Long Course","code":"MTH.B301"}
    ]));
    // The exam timetable names one of them; the page folds away the rest.
    data["exams"] = stored_rows(
        "exams",
        json!([{"id":"final","academicYear":2026,"level":"undergraduate","quarter":"4Q","courseCode":"LAW.X376","date":"2027-01-25","label":{"ja":"試験"},"periods":[3,4],"room":{"ja":"W9-101"},"rooms":[],"status":"scheduled","sourceIds":["notice"],"sourcePages":[1]}]),
    );
    data["memberships"] = stored_rows(
        "memberships",
        json!([
            {"courseId":"cross","termId":"2026-4Q","status":"registered"},
            {"courseId":"alias-only","termId":"2026-4Q","status":"lms-member"},
            {"courseId":"manual","termId":"2026-4Q","status":"declared"},
            {"courseId":"withdrawn","termId":"2026-4Q","status":"withdrawn"}
        ]),
    );

    let WorkspaceQueryResult::ExamCourses(list) = query(
        &data,
        &SchoolReads::fixture(&data),
        WorkspaceQuery::ExamCourses,
    )
    .unwrap() else {
        panic!("expected this quarter's past-exam courses");
    };
    let courses: Vec<_> = list
        .courses
        .iter()
        .map(|course| (course.course_id.as_str(), course.subject_codes.clone()))
        .collect();
    // "multi" is only planned in 4Q (a plan item), so it is not listed.
    assert_eq!(
        courses,
        [
            ("cross", vec!["ENT.B101".to_owned()]),
            ("alias-only", vec!["LAW.X376".to_owned()]),
            ("manual", vec![]),
        ]
    );
    let examined: Vec<_> = list
        .courses
        .iter()
        .filter(|course| course.has_exam)
        .map(|course| course.course_id.as_str())
        .collect();
    assert_eq!(examined, ["alias-only"]);
}

#[test]
fn a_three_q_four_q_course_belongs_to_every_quarter_it_is_placed_in() {
    let data = multi_quarter_workspace();
    let at = |raw: &str| DateTime::parse_from_rfc3339(raw).unwrap();
    assert_eq!(scheduled_courses(&data, "2026-4Q")[0].meta.id, "multi");
    assert_eq!(
        course_terms(&data, &read(&data["courses"][0]).unwrap()),
        vec!["2026-3Q", "2026-4Q"]
    );

    // Timetable and Today: 4Q has the course, so Today follows 4Q.
    let overview = overview(&data, "2026-4Q");
    assert_eq!(overview.today_term, "2026-4Q");
    assert_eq!(overview.courses[0].meta.id, "multi");
    assert_eq!(overview.term_course_ids, vec!["multi"]);
    assert!(overview.all_terms.contains(&"2026-4Q".to_string()));
    let monday = resolve_day_agenda(&data, "2026-4Q", "2026-12-07");
    assert_eq!(monday[0].course_id.as_deref(), Some("multi"));

    // Reminders and calendar export.
    let reminders = notification_plan(
        &data,
        &SchoolReads::fixture(&data),
        at("2026-12-07T08:30:00+09:00"),
        at("2026-12-07T09:00:00+09:00"),
    )
    .unwrap();
    assert!(reminders
        .items
        .iter()
        .any(|item| item.key == "class:multi-weekly-0850-1030-2026-12-07"));
    let ics = export_quarter_ics(
        &data,
        &SchoolReads::fixture(&data),
        "2026-4Q",
        CalendarExportScope::Courses,
        at("2026-12-01T00:00:00Z"),
    )
    .unwrap();
    assert!(ics.contains("UID:multi-weekly-0850-1030-2026-12-07@isctcompanion.local"));

    // Work for the course counts in 4Q, and its class times continue into 4Q.
    let tasks = task_view(&data, at("2026-12-07T07:00:00+09:00")).unwrap();
    assert_eq!(tasks.by_term["2026-4Q"].due_this_week_ids, vec!["report"]);
    assert_eq!(tasks.by_term["2026-3Q"].due_this_week_ids, vec!["report"]);
    let classes = course_classes(&data, &SchoolReads::fixture(&data), "multi").unwrap();
    let last_3q = classes
        .iter()
        .position(|class| class.date == "2026-11-23")
        .unwrap();
    assert_eq!(classes[last_3q + 1].date, "2026-12-07");
    assert_eq!(classes[last_3q + 1].start_time, "08:50");

    // Off the 4Q timetable, the course stays in 3Q only.
    let mut off = data.clone();
    off["planItems"][1]["deletedAt"] = json!("2026-12-01T00:00:00Z");
    assert!(scheduled_courses(&off, "2026-4Q").is_empty());
    assert_eq!(today_at(&off, "2026-12-07T07:00:00+09:00").term, "2026-3Q");
}

/// A Monday with two classes, recent materials and assignments in every group.
fn phone_workspace() -> Value {
    let mut data = workspace();
    data["courses"].as_array_mut().unwrap().push(course(json!({"id":"afternoon","termId":"2026-1Q","title":"Afternoon","code":"CSC.T300","color":"#526e91","meetings":[{"days":[1],"startTime":"13:30","endTime":"15:10","room":"W9-325"}]})));
    data["memberships"].as_array_mut().unwrap().push(stored("memberships", json!({"id":"member-2","termId":"2026-1Q","courseId":"afternoon","status":"registered","evidence":{"provider":"school"}})));
    // Rows as LMS ingest writes them: `type` is always "link", the module
    // says what the item is, and a label has no address.
    data["materials"] = json!([
        {"id":"slides-1","courseId":"course","title":"Slides 1","type":"link","module":"resource","sectionNumber":1,"newAt":"2026-04-06T08:00:00+09:00","url":"https://lms.s.isct.ac.jp/2026/mod/resource/view.php?id=101"},
        {"id":"slides-2","courseId":"course","title":"Slides 2","type":"link","module":"resource","sectionNumber":2,"newAt":"2026-04-13T08:00:00+09:00","url":"https://lms.s.isct.ac.jp/2026/mod/resource/view.php?id=102","resourceUrl":"https://lms.s.isct.ac.jp/2026/pluginfile.php/2002/mod_resource/content/1/slides-2.pdf"},
        {"id":"after-class","courseId":"course","title":"Posted after class","type":"link","module":"label","sectionNumber":2,"newAt":"2026-04-13T08:30:00+09:00","url":""},
        {"id":"quiz","courseId":"course","title":"Quiz","type":"link","module":"quiz","sectionNumber":3,"newAt":"2026-04-13T08:00:00+09:00"}
    ]);
    data["assignments"] = stored_rows(
        "assignments",
        json!([
            {"id":"late","courseId":"course","title":"Late","dueAt":"2026-04-11T23:59:00+09:00"},
            {"id":"ancient","courseId":"course","title":"Ancient","dueAt":"2026-03-01T23:59:00+09:00"},
            {"id":"tonight","courseId":"afternoon","title":"Tonight","dueAt":"2026-04-13T23:59:00+09:00"},
            {"id":"soon","courseId":"course","title":"Soon","dueAt":"2026-04-16T12:00:00+09:00"},
            {"id":"next-week","courseId":"afternoon","title":"Next week","dueAt":"2026-04-22T23:59:00+09:00"},
            {"id":"undated","courseId":"course","title":"Undated","dueAt":null},
            {"id":"pin","courseId":"course","title":"Pinned","dueAt":"2026-04-25T23:59:00+09:00","pinned":true},
            {"id":"done","courseId":"course","title":"Done","dueAt":"2026-04-14T23:59:00+09:00","submission":"submitted"},
            {"id":"graded","courseId":"afternoon","title":"Graded","dueAt":"2026-04-10T23:59:00+09:00","submission":"graded","grade":"8/10","gradedAt":"2026-04-12T09:00:00+09:00"},
            {"id":"gone","courseId":"course","title":"Gone","dueAt":"2026-04-15T23:59:00+09:00","hidden":true}
        ]),
    );
    data
}

#[test]
fn today_surfaces_expire_the_same_exam_and_keep_overlapping_classes_running() {
    let mut data = phone_workspace();
    data["courses"][1]["meetings"][0]["startTime"] = json!("9:00");
    data["courses"][1]["meetings"][0]["endTime"] = json!("10:00");
    data["courses"][1]["meetings"]
        .as_array_mut()
        .unwrap()
        .push(meeting(json!({
            "days":[1], "startTime":"13:30", "endTime":"15:10"
        })));
    let exam_key = "afternoon-weekly-0900-1000-2026-04-13";
    mark_session(&mut data, exam_key, "exam");
    let school = SchoolReads::fixture(&data);
    let read = |time| {
        let now = parse_timestamp(time).unwrap();
        (
            crate::views::today_agenda::read(&data, &school, None, now).unwrap(),
            today_view(&data, &school, now).unwrap(),
        )
    };
    let (before, mobile) = read("2026-04-12T23:55:00Z");
    assert_eq!(before.today, "2026-04-13");
    assert_eq!(mobile.upcoming[0].occurrence.key, exam_key);
    assert!(before
        .rows
        .iter()
        .any(|row| { row.occurrence.key == exam_key && row.status == Some(AgendaStatus::Next) }));
    let (desktop, mobile) = read("2026-04-13T09:30:00+09:00");
    assert_eq!(desktop.exams[0].key, exam_key);
    assert_eq!(mobile.upcoming_exams[0].key, exam_key);
    assert_eq!(desktop.next_boundary, "2026-04-13T10:00:00+09:00");
    assert_eq!(
        mobile.next_boundary.as_deref(),
        Some(desktop.next_boundary.as_str())
    );
    let row = |desktop: &TodayAgenda| {
        desktop
            .rows
            .iter()
            .find(|row| row.occurrence.key == exam_key)
            .unwrap()
            .status
    };
    assert_eq!(row(&desktop), Some(AgendaStatus::Now));
    let (desktop, mobile) = read(&desktop.next_boundary);
    assert!(desktop.exams.is_empty());
    assert!(mobile.upcoming_exams.is_empty());
    assert_eq!(row(&desktop), Some(AgendaStatus::Earlier));
}

#[test]
fn today_moves_through_the_day_and_board_resolves_the_task_timeline() {
    let data = phone_workspace();
    let today = |raw: &str| today_at(&data, raw);
    let stack = |view: &TodayView| -> Vec<(String, String)> {
        view.upcoming
            .iter()
            .map(|item| {
                (
                    item.occurrence.date.clone(),
                    item.occurrence.course_id.clone().unwrap_or_default(),
                )
            })
            .collect()
    };

    // Before the first class: the stack leads with it, its period from the
    // table, and runs on into the next class day for three classes.
    let morning = today("2026-04-13T08:00:00+09:00");
    assert_eq!(morning.phase, TodayPhase::BeforeClasses);
    assert_eq!(morning.teaching_week, Some(2));
    assert!(morning.hero.is_none());
    assert_eq!(morning.upcoming[0].periods, Some([1, 2]));
    assert_eq!(
        stack(&morning),
        [
            ("2026-04-13".into(), "course".into()),
            ("2026-04-13".into(), "afternoon".into()),
            ("2026-04-20".into(), "course".into()),
        ]
    );
    assert_eq!(
        morning.next_boundary.as_deref(),
        Some("2026-04-13T08:50:00+09:00")
    );

    // In class: newest material and this course's open work, then today's
    // other deadlines. A label is text on the course page, not a material
    // to open, even when it is the newest row.
    let class = today("2026-04-13T09:00:00+09:00");
    assert_eq!(class.phase, TodayPhase::InClass);
    assert_eq!(class.class_materials[0].material_id, "slides-2");
    // 新着 is not only for days off: a new item shows on a class day too,
    // even one the class card already lists.
    assert!(class
        .recent
        .iter()
        .any(|item| matches!(item, RecentItem::Material(row) if row.material_id == "slides-2")));
    assert!(class.class_materials[0].added_today);
    // Today opens a row from the same address and calls it the same kind as
    // the course page, so a row cannot open on one and fail on the other.
    let lesson_item = course_content(
        &data,
        &SchoolReads::fixture(&data),
        "course",
        DateTime::parse_from_rfc3339("2026-04-13T09:00:00+09:00").unwrap(),
    )
    .unwrap()
    .unwrap()
    .lessons
    .iter()
    .flat_map(|lesson| &lesson.items)
    .find(|item| item.material_id == "slides-2")
    .cloned()
    .unwrap();
    let material = &class.class_materials[0];
    assert_eq!(
        (Some(material.url.as_str()), material.kind),
        (lesson_item.source.as_deref(), lesson_item.kind)
    );
    assert!(class
        .class_materials
        .iter()
        .all(|m| m.material_id != "quiz"));
    assert_eq!(assignment_ids(&class.class_assignments), ["soon"]);
    // The class in progress is the hero, never also the stack's first card.
    assert_eq!(
        class.hero.as_ref().unwrap().occurrence.course_id.as_deref(),
        Some("course")
    );
    assert_eq!(
        class.upcoming[0].occurrence.course_id.as_deref(),
        Some("afternoon")
    );
    assert_eq!(
        class.next_boundary.as_deref(),
        Some("2026-04-13T10:30:00+09:00")
    );

    let between = today("2026-04-13T11:00:00+09:00");
    assert_eq!(between.phase, TodayPhase::BetweenClasses);
    assert!(between.hero.is_none());
    assert_eq!(
        between.upcoming[0].occurrence.course_id.as_deref(),
        Some("afternoon")
    );

    // After classes: tonight's deadline leads, then the next class day.
    let evening = today("2026-04-13T21:10:00+09:00");
    assert_eq!(evening.phase, TodayPhase::AfterClasses);
    // The deadline shown leaves at its due time, before midnight's boundary.
    assert_eq!(
        evening.next_boundary.as_deref(),
        Some("2026-04-13T23:59:00+09:00")
    );
    assert_eq!(evening.deadline_hero.unwrap().assignment_id, "tonight");
    assert_eq!(evening.upcoming[0].occurrence.date, "2026-04-20");

    // The published widget follows the same courses and task groups across a
    // day, and repeated publication within that day cannot move its entries.
    let now = |raw: &str| DateTime::parse_from_rfc3339(raw).unwrap().to_utc();
    let school = SchoolReads::fixture(&data);
    let morning_at = now("2026-04-13T08:00:00+09:00");
    let evening_at = now("2026-04-13T21:10:00+09:00");
    let snapshot = widgets::project(&data, &school, morning_at).unwrap();
    let same_day = widgets::project(&data, &school, evening_at).unwrap();
    assert_eq!(snapshot.content_hash, same_day.content_hash);
    let mut outdated = data.clone();
    let assignments = outdated["assignments"].as_array_mut().unwrap();
    assignments
        .iter_mut()
        .find(|row| row["id"] == "graded")
        .unwrap()["lmsCourseId"] = json!(8);
    outdated["lmsCourses"] = json!([{"lmsId":8,"year":2026,"quarters":["1Q"]}]);
    let at = |time: &str| json!({"fetchedAt":time});
    outdated["freshness"] = json!({
        (Key::lms_enrolment().to_string()): at("2026-04-13T08:00:00+09:00"),
        (Key::lms_deadlines().to_string()): at("2026-04-13T08:00:00+09:00"),
        (Key::lms_assignments(8).to_string()): at("2026-04-12T20:00:00+09:00"),
    });
    let active_snapshot = |data: &Value| {
        let projected =
            serde_json::to_value(widgets::project(data, &school, morning_at).unwrap()).unwrap();
        projected["assignmentEntries"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|entry| now(entry["effectiveAt"].as_str().unwrap()) <= morning_at)
            .unwrap()["content"]["freshness"]["availability"]
            .clone()
    };
    // A fetched but expired course detail only affects work shown by the widget.
    assert_eq!(active_snapshot(&outdated), "fresh");
    let open = outdated["assignments"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == "tonight")
        .unwrap();
    open["lmsCourseId"] = json!(8);
    assert_eq!(active_snapshot(&outdated), "cached");
    let wire = serde_json::to_value(snapshot).unwrap();
    let entry_at = |kind: &str, at| {
        wire[kind]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|entry| now(entry["effectiveAt"].as_str().unwrap()) <= at)
            .unwrap()["content"]
            .clone()
    };
    let widget_morning = entry_at("courseEntries", morning_at);
    let widget_evening = entry_at("courseEntries", evening_at);
    assert_eq!(
        widget_morning["primary"]["destination"]["key"],
        morning.upcoming[0].occurrence.key
    );
    assert_eq!(
        widget_evening["primary"]["destination"]["key"],
        evening.upcoming[0].occurrence.key
    );

    // A day without classes shows deadlines, recent changes and the next class.
    let mut off = data.clone();
    off["exceptions"] = json!([{"id":"off","date":"2026-04-13","type":"no-class","label":"Trip"}]);
    let holiday = today_at(&off, "2026-04-13T12:00:00+09:00");
    assert_eq!(holiday.phase, TodayPhase::NoClasses);
    assert!(holiday.no_classes);
    assert_eq!(holiday.calendar_notice.as_deref(), Some("Trip"));
    assert!(holiday.hero.is_none());
    // The FFI crosses as JSON, so the variant tag must survive a round trip.
    let crossed: TodayView =
        serde_json::from_value(serde_json::to_value(&holiday).unwrap()).unwrap();
    let recent = |view: TodayView| -> Vec<String> {
        view.recent
            .into_iter()
            .map(|item| match item {
                RecentItem::Grade(row) => row.assignment_id,
                RecentItem::Material(row) => row.material_id,
            })
            .collect()
    };
    assert_eq!(recent(crossed), ["slides-2", "graded"]);
    assert_eq!(holiday.upcoming[0].occurrence.date, "2026-04-20");
    // An item opened since its last change is no longer new; one opened
    // before a newer change is new again.
    let opened = crate::views::today::recent_version(
        &off,
        crate::views::today::RecentKind::Material,
        "slides-2",
    );
    off["recentSeen"] = json!({
        "material:slides-2": opened,
        "grade:graded": "2026-04-11T09:00:00+09:00",
    });
    let seen = today_at(&off, "2026-04-13T12:00:00+09:00");
    assert_eq!(recent(seen), ["graded"]);
    // Read all records what is new now under the keys and versions that
    // hide it, so nothing is new afterwards.
    let now = chrono::DateTime::parse_from_rfc3339("2026-04-13T12:00:00+09:00").unwrap();
    let unseen = unseen_recent(&off, now);
    let keys: Vec<_> = unseen.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["grade:graded"]);
    for (key, version) in unseen {
        off["recentSeen"][key] = json!(version);
    }
    let read = today_at(&off, "2026-04-13T12:00:00+09:00");
    assert!(read.recent.is_empty());

    // The default board resolves global Today and the full archive.
    let WorkspaceQueryResult::AssignmentBoard(board) = query(
        &data,
        &SchoolReads::fixture(&data),
        WorkspaceQuery::AssignmentBoard {
            now: "2026-04-13T12:00:00+09:00".into(),
            term: None,
        },
    )
    .unwrap() else {
        panic!("board expected")
    };
    assert_eq!(assignment_ids(&board.today.pinned), ["pin"]);
    assert_eq!(assignment_ids(&board.today.due_today), ["tonight"]);
    assert_eq!(assignment_ids(&board.today.due_this_week), ["soon"]);
    assert_eq!(assignment_ids(&board.today.due_next_week), ["next-week"]);
    assert!(board.today.later.is_empty());
    // Overdue for a week at most, hidden and submitted work never.
    assert_eq!(assignment_ids(&board.today.past_recent), ["late"]);
    assert_eq!(
        board.today.past_recent[0]
            .deadline
            .as_ref()
            .unwrap()
            .countdown_tone,
        "past"
    );
    assert!(board.today.undated.is_empty() && board.today.hidden.is_empty());
    assert_eq!(assignment_ids(&board.record.due_today), ["tonight"]);
    assert_eq!(assignment_ids(&board.record.due_tomorrow), ["done"]);
    assert_eq!(assignment_ids(&board.record.due_this_week), ["soon"]);
    assert_eq!(assignment_ids(&board.record.undated), ["undated"]);
    assert_eq!(
        assignment_ids(&board.record.past_recent),
        ["late", "graded"]
    );
    assert_eq!(assignment_ids(&board.record.past_earlier), ["ancient"]);
    assert_eq!(assignment_ids(&board.record.hidden), ["gone"]);
    assert_eq!(board.record.past_recent[1].grade.as_deref(), Some("8/10"));
    assert!(board.record.past_recent[1].submitted);
    // Another quarter, asked by name, is read from the same timeline: none of
    // 1Q's work, and a malformed name is refused.
    let other = |term: &str| {
        query(
            &data,
            &SchoolReads::fixture(&data),
            WorkspaceQuery::AssignmentBoard {
                now: "2026-04-13T12:00:00+09:00".into(),
                term: Some(term.into()),
            },
        )
    };
    let Ok(WorkspaceQueryResult::AssignmentBoard(second)) = other("2026-2Q") else {
        panic!("board expected")
    };
    assert!(second.record.due_this_week.is_empty() && second.record.past_recent.is_empty());
    assert!(other("spring").is_err());
}

#[test]
fn ics_folds_utf8() {
    let mut data = workspace();
    data["events"] = stored_rows(
        "events",
        json!([{"id":"event","termId":"2026-1Q","days":[1],"title":"日本語".repeat(30),"room":"","startTime":"22:30","endTime":"23:30"}]),
    );
    let ics = export_quarter_ics(
        &data,
        &SchoolReads::fixture(&data),
        "2026-1Q",
        CalendarExportScope::CoursesAndEvents,
        DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z").unwrap(),
    )
    .unwrap();
    assert!(ics.contains("DTEND;TZID=Asia/Tokyo:20260413T233000"));
    assert!(ics.split("\r\n").all(|line| line.len() <= 75));
}

#[test]
fn course_detail_projects_visible_rows_in_section_and_deadline_order() {
    let data = json!({
        "courses":[course(json!({"id":"c","code":" csc.t101 ","offeringId":"o","termId":"2026-3Q"}))],
        "memberships":stored_rows("memberships", json!([{"courseId":"c","termId":"2026-3Q","status":"lms-member","evidence":{"provider":"lms"}}])),
        "offerings":[{"id":"o","code":"LAS.A101","format":{"kinds":["lecture"]}}],
        "materials":[
            {"id":"later","courseId":"c","session":2},
            {"id":"first","courseId":"c","session":9,"sectionNumber":1},
            {"id":"same-section","courseId":"c","session":1},
            {"id":"deleted","courseId":"c","session":0,"deletedAt":"x"},
            {"id":"private","courseId":"c","session":0,"visible":false},
            {"id":"assignment-module","courseId":"c","module":"assign"},
            {"id":"quiz-module","courseId":"c","module":"quiz"},
            {"id":"other-course","courseId":"other","session":0}
        ],
        "assignments":stored_rows("assignments", json!([
            {"id":"no-date","courseId":"c","dueAt":null},
            {"id":"later","courseId":"c","dueAt":"2026-10-20T00:00:00Z"},
            {"id":"early","courseId":"c","dueAt":"2026-10-17T00:00:00Z"},
            {"id":"hidden","courseId":"c","hidden":true},
            {"id":"deleted","courseId":"c","deletedAt":"x"}
        ])),
        "exams":stored_rows("exams", json!([
            {"id":"late","academicYear":2026,"quarter":"3Q","courseCode":"CSC.T101","date":"2026-11-02","status":"scheduled"},
            {"id":"early","academicYear":2026,"quarter":"3Q","courseCode":"csc.t101 ","date":"2026-11-01","status":"scheduled"},
            {"id":"missing","courseCode":"CSC.T101","status":"scheduled","missingSince":"x"},
            {"id":"cancelled","courseCode":"CSC.T101","date":"2026-05-29","status":"cancelled"}
        ]))
    });
    let request: WorkspaceQuery = serde_json::from_value(
        json!({"kind":"courseDetail","courseId":"c","now":"2026-04-01T00:00:00+09:00"}),
    )
    .unwrap();
    let WorkspaceQueryResult::CourseDetail(view) =
        query(&data, &SchoolReads::fixture(&data), request).unwrap()
    else {
        panic!("wrong result kind")
    };
    assert_eq!(view.material_ids, ["first", "same-section", "later"]);
    assert_eq!(view.sections, [1, 2]);
    assert_eq!(view.assignment_ids, ["early", "later", "no-date"]);
    assert_eq!(
        view.exams
            .iter()
            .map(|exam| exam.id.as_str())
            .collect::<Vec<_>>(),
        ["early", "late"]
    );
    assert_eq!(view.format.unwrap().kinds, ["lecture"]);
    // The course's catalog code finds it too.
    assert_eq!(
        lecture_search(
            &data,
            &SchoolReads::fixture(&data),
            Some("2026-3Q"),
            "las.a101"
        )
        .course_ids,
        ["c"]
    );
    assert!(
        course_detail(&data, &SchoolReads::fixture(&data), "unknown")
            .material_ids
            .is_empty()
    );
    // Files go where earlier desktop releases put them: every other UTF-16
    // unit is replaced, so an emoji takes two underscores.
    let files = files_of(&shown(&data, "c").unwrap());
    assert_eq!(
        (files.term.as_str(), files.course.as_str()),
        ("2026-3Q", "_csc.t101_")
    );
    assert_eq!(folder_name("線形代数🙂"), "______");
    assert_eq!(folder_name(".."), "course");
    assert_eq!(folder_name(&"a".repeat(130)).len(), 120);

    // Links: the LMS record matched by offering, then the syllabus page
    // Core builds from the offering id, in the content language.
    assert_eq!(view.lms_url, None);
    assert_eq!(
        view.syllabus_url.as_deref(),
        Some("https://syllabus.s.isct.ac.jp/courses/-/-/-/o?hl=en")
    );
    let mut japanese = data.clone();
    japanese["settings"] = json!({"contentLanguage":"ja"});
    assert_eq!(
        course_detail(&japanese, &SchoolReads::fixture(&japanese), "c")
            .syllabus_url
            .as_deref(),
        Some("https://syllabus.s.isct.ac.jp/courses/-/-/-/o")
    );
    let mut linked = data.clone();
    linked["lmsCourses"] = json!([
        {"lmsId":7,"offeringId":"other","url":"https://lms.s.isct.ac.jp/2026/course/view.php?id=7"},
        {"lmsId":8,"offeringId":"o","url":"https://lms.s.isct.ac.jp/2026/course/view.php?id=8"}
    ]);
    // A stored link of another form never reaches the shell.
    linked["offerings"][0]["syllabusUrl"] = json!("https://syllabus.s.isct.ac.jp/courses?jwc=o");
    let view = course_detail(&linked, &SchoolReads::fixture(&linked), "c");
    assert_eq!(
        view.lms_url.as_deref(),
        Some("https://lms.s.isct.ac.jp/2026/course/view.php?id=8")
    );
    assert_eq!(view.lms_course_id, Some(8));
    assert_eq!(
        view.syllabus_url.as_deref(),
        Some("https://syllabus.s.isct.ac.jp/courses/-/-/-/o?hl=en")
    );
    // Without an offering, the offering a シラバス link names (the 教務
    // `courses?jwc=` form included); other links are not syllabus pages.
    for (url, expected) in [
        (
            "https://syllabus.s.isct.ac.jp/courses?jwc=202602431",
            Some("https://syllabus.s.isct.ac.jp/courses/-/-/-/202602431?hl=en"),
        ),
        (
            "https://syllabus.s.isct.ac.jp/courses/2026/CSC.T263/202602427",
            Some("https://syllabus.s.isct.ac.jp/courses/-/-/-/202602427?hl=en"),
        ),
        ("https://example.invalid/courses?jwc=202602431", None),
    ] {
        let manual = json!({"courses":[course(json!({"id":"m","termId":"2026-3Q","url":url}))]});
        assert_eq!(
            course_detail(&manual, &SchoolReads::fixture(&manual), "m")
                .syllabus_url
                .as_deref(),
            expected,
            "{url}"
        );
    }
    // An LMS-sourced course links to itself and has no syllabus without an offering.
    let lms = json!({"courses":[course(json!({"id":"l","termId":"2026-3Q","source":{"provider":"lms","externalId":"9"},"url":"https://lms.s.isct.ac.jp/2026/course/view.php?id=9"}))]});
    let view = course_detail(&lms, &SchoolReads::fixture(&lms), "l");
    assert_eq!(
        view.lms_url.as_deref(),
        Some("https://lms.s.isct.ac.jp/2026/course/view.php?id=9")
    );
    assert_eq!(view.lms_course_id, Some(9));
    assert_eq!(view.syllabus_url, None);
}

#[test]
fn query_request_contracts_reject_unstructured_inputs() {
    for request in [
        json!({"kind":"validateAcademicProfile","profile":[]}),
        json!({"kind":"courseCheck","meetings":[{"days":"Monday"}]}),
    ] {
        assert!(serde_json::from_value::<WorkspaceQuery>(request).is_err());
    }
}

#[test]
fn date_range_unifies_cross_quarter_view_and_ics_with_cancelled_context() {
    let mut data = workspace();
    data["academicCalendar"] = json!([
        {"id":"calendar:2026:quarter-start:3Q","academicYear":2026,"quarter":"3Q","date":"2026-09-28","type":"quarter-start"},
        {"id":"calendar:2026:quarter-end:3Q","academicYear":2026,"quarter":"3Q","date":"2026-12-02","type":"quarter-end"},
        {"id":"calendar:2026:quarter-start:4Q","academicYear":2026,"quarter":"4Q","date":"2026-12-03","type":"quarter-start"},
        {"id":"calendar:2026:quarter-end:4Q","academicYear":2026,"quarter":"4Q","date":"2027-02-08","type":"quarter-end"},
        {"id":"off","date":"2026-12-01","type":"holiday","label":{"en":"Rest day"}}
    ]);
    data["courses"][0]["termId"] = json!("2026-3Q");
    data["courses"][0]["meetings"] = meetings(json!([
        {"days":[1,2],"periods":[1,2]}, {"days":[3],"periods":[3,4]}
    ]));
    let mut fourth = data["courses"][0].clone();
    fourth["id"] = json!("fourth");
    fourth["termId"] = json!("2026-4Q");
    fourth["meetings"] = meetings(json!([{"days":[4,5],"periods":[1,2]}]));
    let maybe = course(json!({
        "id":"maybe","termId":"2026-4Q","meetings":[{"days":[4],"periods":[5,6]}]
    }));
    data["courses"].as_array_mut().unwrap().push(fourth);
    data["courses"].as_array_mut().unwrap().push(maybe);
    data["memberships"] = stored_rows(
        "memberships",
        json!([
            {"id":"m3","courseId":"course","termId":"2026-3Q"},
            {"id":"m4","courseId":"fourth","termId":"2026-4Q"}
        ]),
    );
    // Only planned for 4Q: on the timetable, without a membership there.
    data["planItems"] = stored_rows(
        "planItems",
        json!([{"id":"p4","courseId":"maybe","termId":"2026-4Q"}]),
    );
    data["events"] = stored_rows(
        "events",
        json!([
            {"id":"weekly3","termId":"2026-3Q","title":"Third-quarter event","days":[1],"startTime":"07:10","endTime":"08:00"},
            {"id":"weekly4","termId":"2026-4Q","title":"Fourth-quarter event","days":[1],"startTime":"12:30","endTime":"13:00"},
            {"id":"dated","termId":"2026-4Q","title":"Dated event","date":"2026-12-02","startTime":"12:30","endTime":"13:00"},
            {"id":"bad-clock","termId":"2026-3Q","title":"Imported event","days":[1],"startTime":"09:00","endTime":"24:00"}
        ]),
    );
    data["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([{"id":"move","targetKind":"course","targetKey":"course-weekly-1-2026-12-02","date":"2026-12-04","periods":[3,4]}]),
    );
    mark_session(&mut data, "fourth-weekly-0850-1030-2026-12-04", "cancelled");
    let agendas = days_between(&data, "2026-11-30", "2026-12-06");
    assert_eq!(agendas.len(), 7);
    assert!(agendas[0].occurrences.iter().any(|b| b.id == "course"));
    assert!(!agendas[0].occurrences.iter().any(|b| b.id == "weekly4"));
    assert_eq!(agendas[1].calendar_notice.as_deref(), Some("Rest day"));
    assert!(agendas[1].no_classes);
    assert!(agendas[1]
        .occurrences
        .iter()
        .any(|b| b.id == "course" && b.cancelled == Some(true)));
    assert!(!agendas[2].occurrences.iter().any(|b| b.id == "course"));
    // A one-date event synced from an older app has no weekday to repeat on.
    assert!(!agendas
        .iter()
        .any(|day| day.occurrences.iter().any(|b| b.id == "dated")));
    assert!(agendas[3].occurrences.iter().any(|b| b.id == "fourth"));
    // Planned is judged against each block's own quarter, so it holds
    // whichever quarter the view is asked from (the loop below).
    let planned = |day: &DatedAgenda, id: &str| {
        day.occurrences
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.planned)
    };
    assert_eq!(planned(&agendas[0], "course"), Some(None));
    assert_eq!(planned(&agendas[3], "fourth"), Some(None));
    assert_eq!(planned(&agendas[3], "maybe"), Some(Some(true)));
    // Only a class that takes place, and is the person's, takes a room.
    let editable = |day: &DatedAgenda, id: &str| {
        let block = day.occurrences.iter().find(|b| b.id == id);
        block.is_some_and(|b| b.room_editable == Some(true))
    };
    assert!(editable(&agendas[0], "course"));
    assert!(!editable(&agendas[0], "weekly3"));
    assert!(!editable(&agendas[1], "course"));
    assert!(!editable(&agendas[3], "maybe"));
    assert!(agendas[4]
        .occurrences
        .iter()
        .any(|b| b.id == "course" && b.overridden == Some(true)));
    assert!(agendas[4]
        .occurrences
        .iter()
        .any(|b| b.id == "fourth" && b.mark == Some(SessionMark::Cancelled)));
    assert_eq!(
        agendas[0]
            .occurrences
            .iter()
            .filter(|b| b.id == "weekly3")
            .count(),
        1
    );
    let today = |date: &str| {
        let WorkspaceQueryResult::TodayAgenda(view) = query(
            &data,
            &SchoolReads::fixture(&data),
            serde_json::from_value(json!({
                "kind": "todayAgenda", "date": date, "now": "2026-11-30T08:00:00+09:00"
            }))
            .unwrap(),
        )
        .unwrap() else {
            panic!("Today agenda expected")
        };
        view
    };
    let ids = |date| {
        today(date)
            .rows
            .into_iter()
            .map(|row| row.occurrence.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids("2026-11-30"), ["weekly3", "course"]);
    let holiday = today("2026-12-01");
    assert!(holiday.rows.is_empty());
    assert_eq!(holiday.calendar_notice.as_deref(), Some("Rest day"));
    assert_eq!(ids("2026-12-04"), ["course"]);

    let weeks = timetable_weeks(&data, "2026-11-30", 1);
    // The Monday event widens its own week's axis, not the adjacent week.
    assert_eq!(weeks[1].axis.stops[0].minutes, 7 * 60 + 10);
    assert_eq!(weeks[2].axis.stops[0].minutes, 8 * 60 + 50);
    let ics = export_calendar_ics(
        &data,
        &SchoolReads::fixture(&data),
        "2026-11-30",
        "2026-12-06",
        CalendarExportScope::CoursesAndEvents,
        DateTime::parse_from_rfc3339("2026-10-16T00:00:00Z").unwrap(),
    )
    .unwrap();
    assert!(!ics.contains("UID:course-weekly-0850-1030-2026-12-01@"));
    // A quarter export uses the same range resolver, including an incoming move.
    let fourth_ics = export_quarter_ics(
        &data,
        &SchoolReads::fixture(&data),
        "2026-4Q",
        CalendarExportScope::Courses,
        DateTime::parse_from_rfc3339("2026-10-16T00:00:00Z").unwrap(),
    )
    .unwrap();
    assert!(fourth_ics.contains("UID:course-weekly-1045-1225-2026-12-02@"));
    assert!(!fourth_ics.contains("UID:course-weekly-0850-1030-2026-11-30@"));
    assert!(calendar_between(
        &data,
        &SchoolReads::fixture(&data),
        "2026-12-06",
        "2026-11-30"
    )
    .is_err());
    assert!(calendar_between(
        &data,
        &SchoolReads::fixture(&data),
        "2026-01-01",
        "2027-01-03"
    )
    .is_err());
}

#[test]
fn profile_form_preserves_identity_and_validates_or_resets_the_clock() {
    // An otherwise-default profile can change class times without inventing
    // grade labels or overriding the official quarter calendar.
    let mut profile = json!({"name":"Personal program","gradePath":[],"years":[],
        "studyEnrollments":[{"stage":"master","entryKind":"regular","entryGrade":1,"admittedTerm":"2026-1Q"}]});
    let mut table = default_teaching_periods();
    table[0].start_time = "07:30".into();
    profile["teachingPeriods"] = serde_json::to_value(&table).unwrap();
    let normalized = validate_academic_profile(&profile).unwrap();
    assert_eq!(normalized["studyEnrollments"], profile["studyEnrollments"]);
    let WorkspaceQueryResult::AcademicProfile(wire) = query(
        &workspace(),
        &SchoolReads::default(),
        WorkspaceQuery::ValidateAcademicProfile {
            profile: serde_json::from_value(profile.clone()).unwrap(),
        },
    )
    .unwrap() else {
        panic!("profile expected")
    };
    assert_eq!(wire, normalized);
    let mut duplicate = profile.clone();
    duplicate["studyEnrollments"]
        .as_array_mut()
        .unwrap()
        .push(profile["studyEnrollments"][0].clone());
    let error = query(
        &workspace(),
        &SchoolReads::default(),
        WorkspaceQuery::ValidateAcademicProfile {
            profile: serde_json::from_value(duplicate).unwrap(),
        },
    )
    .unwrap_err();
    let failure = crate::error::CoreFailure::of(&error);
    assert_eq!(failure.code, crate::error::ErrorCode::StudyDuplicateTerm);
    assert_eq!(failure.params["term"], "2026-1Q");
    let mut data = workspace();
    data["academicProfile"] = normalized;
    data["courses"][0]["meetings"][0]["periods"] = json!([1, 2]);
    assert_eq!(
        days_between(&data, "2026-04-13", "2026-04-13")[0].occurrences[0].start_time,
        "07:30"
    );
    table[0].end_time = "11:00".into(); // overlaps 3–4
    profile["teachingPeriods"] = serde_json::to_value(&table).unwrap();
    assert!(validate_academic_profile(&profile).is_err());
    profile["teachingPeriods"] = Value::Null;
    data["academicProfile"] = validate_academic_profile(&profile).unwrap();
    assert_eq!(teaching_periods(&data).unwrap(), default_teaching_periods());
    // A start outside its academic year would overlap another year's quarters.
    profile["years"] = json!([{"academicYear":2027,"quarterStarts":{
        "1Q":"2026-11-01","2Q":"2027-06-01","3Q":"2027-10-01","4Q":"2027-12-01"}}]);
    assert!(validate_academic_profile(&profile).is_err());
    profile["years"] = json!([]);
    profile["studyEnrollments"][0]["admittedTerm"] = json!("bad-term");
    assert!(validate_academic_profile(&profile).is_err());
}

#[test]
fn date_range_crosses_academic_years_and_merges_conflicts_once() {
    let mut data = workspace();
    data["academicCalendar"] = json!([
        {"id":"calendar:2026:quarter-start:4Q","academicYear":2026,"quarter":"4Q","date":"2026-12-03","type":"quarter-start"},
        {"id":"calendar:2026:quarter-end:4Q","academicYear":2026,"quarter":"4Q","date":"2027-03-31","type":"quarter-end"},
        {"id":"calendar:2027:quarter-start:1Q","academicYear":2027,"quarter":"1Q","date":"2027-04-01","type":"quarter-start"},
        {"id":"calendar:2027:quarter-end:1Q","academicYear":2027,"quarter":"1Q","date":"2027-06-09","type":"quarter-end"}
    ]);
    data["courses"][0]["termId"] = json!("2026-4Q");
    data["courses"][0]["meetings"][0]["days"] = json!([1, 4]);
    // One course is placed in both academic years; do not show its 4Q
    // template on Thursday before/after the actual quarter boundary.
    data["memberships"] = stored_rows(
        "memberships",
        json!([
            {"id":"old","courseId":"course","termId":"2026-4Q"},
            {"id":"new","courseId":"course","termId":"2027-1Q"}
        ]),
    );
    data["events"] = stored_rows(
        "events",
        json!([{"id":"event","termId":"2027-1Q","days":[4],"title":"Appointment","room":"","startTime":"09:00","endTime":"09:30"}]),
    );
    let days = days_between(&data, "2027-03-29", "2027-04-04");
    assert_eq!(days[0].occurrences.len(), 1);
    assert_eq!(days[3].occurrences.len(), 2);
    assert!(days[3].occurrences.iter().all(|b| b.conflict == Some(true)));
}

#[test]
fn assignment_reminders_use_configured_times_and_reject_invalid_ones() {
    let mut data = workspace();
    data["settings"]["notifications"]["classes"] = json!(false);
    data["assignments"] = stored_rows(
        "assignments",
        json!([{"id":"report","title":"Report","dueAt":"2026-04-14T18:00:00+09:00"}]),
    );
    data["settings"]["notifications"]["assignmentLeadMinutes"] = json!([180, 30]);
    let from = DateTime::parse_from_rfc3339("2026-04-13T00:00:00+09:00").unwrap();
    let to = DateTime::parse_from_rfc3339("2026-04-14T18:00:00+09:00").unwrap();
    let plan = notification_plan(&data, &SchoolReads::fixture(&data), from, to).unwrap();
    assert_eq!(
        plan.items
            .iter()
            .map(|item| item.at.as_str())
            .collect::<Vec<_>>(),
        ["2026-04-14T15:00:00+09:00", "2026-04-14T17:30:00+09:00"]
    );
    for selected in [vec![17], vec![17, 1, 2, 3, 4, 5, 6, 7]] {
        data["settings"]["notifications"]["assignmentLeadMinutes"] = json!(selected);
        let plan = notification_plan(&data, &SchoolReads::fixture(&data), from, to).unwrap();
        assert_eq!(plan.items.len(), selected.len());
    }
    for invalid in [
        json!([]),
        json!([0]),
        json!([30, 30]),
        json!([10081]),
        json!([1.5]),
        json!(["60"]),
        json!([1, 2, 3, 4, 5, 6, 7, 8, 9]),
    ] {
        data["settings"]["notifications"]["assignmentLeadMinutes"] = invalid;
        assert!(notification_plan(&data, &SchoolReads::fixture(&data), from, to).is_err());
    }
}

#[test]
fn contained_import_slots_do_not_make_a_course_conflict_with_itself() {
    let mut data = workspace();
    data["courses"][0]["meetings"] = meetings(json!([
        {"days":[1],"periods":[5,6,7,8],"room":"M-156"},
        {"days":[1],"periods":[7,8],"room":"M-156"},
        {"days":[4],"periods":[5,6,7,8],"room":"M-156"},
        {"days":[4],"periods":[5,6],"room":"M-156"}
    ]));
    let template = planning_week(&data, &Default::default(), "2026-1Q").unwrap();
    assert_eq!(template.conflict_count, 0);
    assert_eq!(template.days[0].blocks.len(), 1);
    assert_eq!(template.days[3].blocks.len(), 1);
    let daily =
        occurrences_on_date(&data, "2026-1Q", "2026-04-13", AgendaOptions::default()).unwrap();
    assert_eq!(daily.len(), 1);
    assert_eq!(
        (&daily[0].start_time, &daily[0].end_time),
        (&"13:30".to_string(), &"17:05".to_string())
    );
    let mut other = data["courses"][0].clone();
    other["id"] = json!("other");
    other["title"] = json!("Other course");
    other["meetings"] = meetings(json!([{"days":[1],"periods":[7,8],"room":"M-156"}]));
    data["courses"].as_array_mut().unwrap().push(other);
    data["memberships"].as_array_mut().unwrap().push(stored(
        "memberships",
        json!({"id":"other-member","courseId":"other","termId":"2026-1Q"}),
    ));
    let clash = planning_week(&data, &Default::default(), "2026-1Q").unwrap();
    assert_eq!(clash.conflict_count, 1);
    // Each side names the other, so a click on either block can explain it.
    let first = data["courses"][0]["id"].as_str().unwrap().to_string();
    let mut pairs: Vec<_> = clash
        .conflicts
        .iter()
        .map(|c| (c.course_id.clone(), c.with_course_id.clone(), c.day))
        .collect();
    pairs.sort();
    let mut expected = vec![
        (first.clone(), Some("other".to_string()), 1),
        ("other".to_string(), Some(first), 1),
    ];
    expected.sort();
    assert_eq!(pairs, expected);
    let title = data["courses"][0]["title"].as_str().unwrap().to_string();
    let named = |id: &str| {
        clash.days[0]
            .blocks
            .iter()
            .find(|b| b.course_id.as_deref() == Some(id))
            .and_then(|b| b.conflict_with.clone())
    };
    assert_eq!(named("other"), Some(vec![title]));
    assert_eq!(
        named(data["courses"][0]["id"].as_str().unwrap()),
        Some(vec!["Other course".to_string()])
    );
}

/// A weekly event is part of the quarter template: a class over it is a
/// conflict, and a quarter without events is offered the latest earlier
/// quarter's.
#[test]
fn weekly_events_clash_with_classes_and_carry_into_an_empty_quarter() {
    let mut data = workspace();
    data["courses"][0]["meetings"] = meetings(json!([{"days":[1],"periods":[7,8],"room":"M-156"}]));
    data["events"] = stored_rows(
        "events",
        json!([
            {"id":"lab","termId":"2026-1Q","days":[1],"title":"Lab meeting","room":"","startTime":"15:00","endTime":"16:00"},
            {"id":"club","termId":"2026-1Q","days":[5],"title":"Club","room":"","startTime":"18:00","endTime":"19:00","color":"#a34e5d"},
            {"id":"old","termId":"2025-4Q","days":[2],"title":"Old seminar","room":"","startTime":"10:00","endTime":"11:00"}
        ]),
    );
    let week = planning_week(&data, &Default::default(), "2026-1Q").unwrap();
    assert_eq!(week.conflict_count, 1);
    let course = data["courses"][0]["id"].as_str().unwrap();
    assert_eq!(
        week.conflicts
            .iter()
            .map(|c| (
                c.course_id.as_str(),
                c.with_course_id.as_deref(),
                c.with_title.as_str()
            ))
            .collect::<Vec<_>>(),
        [(course, None, "Lab meeting")]
    );
    assert!(week.days[4].blocks.iter().all(|b| b.conflict != Some(true)));
    // A chosen colour is drawn as chosen; an event without one (synced
    // from an older app) still gets a palette colour, not grey.
    assert_eq!(week.days[4].blocks[0].color, "#a34e5d");
    let lab = week.days[0].blocks.iter().find(|b| b.id == "lab").unwrap();
    assert!(COURSE_PALETTE.contains(&lab.color.as_str()));
    assert!(week.carry_over.is_none());

    let later = planning_week(&data, &Default::default(), "2026-2Q").unwrap();
    let offer = later.carry_over.unwrap();
    assert_eq!((offer.term_id.as_str(), offer.count), ("2026-1Q", 2));
    // Nothing earlier than the oldest quarter with events.
    assert!(planning_week(&data, &Default::default(), "2025-4Q")
        .unwrap()
        .carry_over
        .is_none());
    assert!(planning_week(&data, &Default::default(), "2025-3Q")
        .unwrap()
        .carry_over
        .is_none());
}

#[test]
fn exam_lists_agendas_and_reminders_share_term_class_identity_and_personal_edits() {
    let mut data = workspace();
    data["exams"] = stored_rows(
        "exams",
        json!([
            {"id":"mine","sourceKey":"reference:mine","academicYear":2026,"quarter":"1Q","courseCode":"CSC.T241","date":"2026-04-14","periods":[1,2],"status":"scheduled"},
            {"id":"other-class","academicYear":2026,"quarter":"1Q","courseCode":"CSC.T241-02","date":"2026-04-14","status":"scheduled"},
            {"id":"old-year","academicYear":2025,"quarter":"1Q","courseCode":"CSC.T241","date":"2025-04-14","status":"scheduled"},
            {"id":"stale","academicYear":2026,"quarter":"1Q","courseCode":"CSC.T241","date":"2026-04-14","status":"scheduled","missingSince":"x"}
        ]),
    );
    let views = exam_views(&data, &SchoolReads::fixture(&data), "2026-1Q");
    assert_eq!(views.len(), 2);
    let mine = views.iter().find(|row| row.id == "mine").unwrap();
    assert_eq!(mine.course_id.as_deref(), Some("course"));
    assert_eq!(mine.start_time.as_deref(), Some("08:50"));
    let other = views.iter().find(|row| row.id == "other-class").unwrap();
    assert_eq!(other.course_id, None);
    assert_eq!(other.start_time, None); // Unannounced times still have a visible card.
    assert_eq!(
        exam_views(&data, &SchoolReads::fixture(&data), "2025-1Q")[0].course_id,
        None
    );
    assert_eq!(
        course_detail(&data, &SchoolReads::fixture(&data), "course")
            .exams
            .iter()
            .map(|exam| exam.id.as_str())
            .collect::<Vec<_>>(),
        ["mine"]
    );

    data["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([{"id":"edit","targetKey":"reference:mine","targetKind":"exam","courseId":"course","date":"2026-10-19","startTime":"00:30","endTime":"01:30","room":"My room","hidden":false}]),
    );
    data["currentTerm"] = json!("2026-3Q");
    data["settings"]["notifications"] =
        json!({"classes":false,"exams":true,"examLeadMinutes":1440,"assignments":false});
    let now = DateTime::parse_from_rfc3339("2026-10-18T00:20:00+09:00").unwrap();
    let horizon = now + chrono::Duration::minutes(20);
    let plan = notification_plan(&data, &SchoolReads::fixture(&data), now, horizon).unwrap();
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].key, "class:reference:mine");
    assert!(matches!(plan.items[0].priority, NotificationPriority::Exam));
    assert!(plan.items[0].body.contains("My room"));
    let rows = resolve_day_agenda(&data, "2026-1Q", "2026-10-19");
    assert_eq!(rows[0].start_time, "00:30");
    assert_eq!(
        course_detail(&data, &SchoolReads::fixture(&data), "course").exams[0].room,
        "My room"
    );
    data["settings"]["notifications"]["exams"] = json!(false);
    assert!(
        notification_plan(&data, &SchoolReads::fixture(&data), now, horizon)
            .unwrap()
            .items
            .is_empty()
    );
    data["settings"]["notifications"]["exams"] = json!(true);
    // A deleted (unlinked) exam is no longer the student's: no reminder.
    data["scheduleOverrides"][0]["courseId"] = json!("");
    assert!(
        notification_plan(&data, &SchoolReads::fixture(&data), now, horizon)
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        exam_views(&data, &SchoolReads::fixture(&data), "2026-1Q")
            .iter()
            .find(|exam| exam.id == "mine")
            .unwrap()
            .course_id,
        None
    );

    // The same course can have a marked exam in another planned quarter,
    // even when that quarter has no published exam feed.
    data["academicProfile"]["years"] = json!([{"academicYear":2026,"quarterStarts":{
        "2Q":"2026-06-01","3Q":"2026-10-01"
    }}]);
    data["planItems"] = stored_rows(
        "planItems",
        json!([{"id":"second-quarter","termId":"2026-2Q","courseId":"course"}]),
    );
    let key = "course-weekly-0850-1030-2026-06-08";
    mark_session(&mut data, key, "exam");
    let association = exam_association(
        &data,
        &SchoolReads::fixture(&data),
        "reference:mine",
        Some("course"),
    )
    .unwrap();
    assert!(association.conflicts.iter().any(|exam| exam.key == key));
}

#[test]
fn exam_timetable_rows_replace_the_weekly_sessions_of_their_day_unless_marked_as_running() {
    let mut data = workspace();
    data["academicCalendar"][0]["examRanges"] = json!([{"start":"2026-05-28","end":"2026-06-09"}]);
    let exam_week_monday = "2026-06-01";
    data["exams"] = json!([
        // The weekly class meets Mondays 1-2.
        timetable_row("moved", "class", "2026-04-13", [3, 4]),
        timetable_row("extra", "class", "2026-04-15", [5, 6]),
        timetable_row("final", "exam", "2026-04-13", [5, 6]),
        timetable_row("kept", "class", "2026-04-20", [7, 8]),
        timetable_row("exam-week", "class", exam_week_monday, [1, 2]),
        timetable_row("monday-exam", "exam", "2026-04-27", [5, 6]),
        timetable_row("edited-monday-exam", "exam", "2026-05-11", [5, 6]),
    ]);
    // A session the person re-roomed outranks the timetable. A stored row
    // without `targetKind` names a class session too.
    data["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([
            {"id":"mine","targetKey":"course-weekly-0-2026-04-20","room":"My room","hidden":false},
            {"id":"mine-too","targetKey":"course-weekly-0-2026-05-11","targetKind":"course","room":"My room","mark":"class","hidden":false}
        ]),
    );
    convert(&mut data);
    let agenda = |date| {
        resolve_day_agenda(&data, "2026-1Q", date)
            .into_iter()
            .map(|block| (block.kind, block.key, block.start_time, block.room))
            .collect::<Vec<_>>()
    };
    let session = |key: &str, start: &str, room: &str| {
        (
            OccurrenceKind::Course,
            key.to_string(),
            start.to_string(),
            room.to_string(),
        )
    };
    assert_eq!(
        agenda("2026-04-13"),
        [
            session("reference:moved", "10:45", "W8E-E207"),
            (
                OccurrenceKind::Exam,
                "reference:final".into(),
                "13:30".into(),
                "W8E-E207".into(),
            ),
        ]
    );
    assert_eq!(
        agenda("2026-04-15"),
        [session("reference:extra", "13:30", "W8E-E207")]
    );
    // The person's room on the replaced session does not say it runs: the
    // timetable's state of the day stands until they mark it as running.
    assert_eq!(
        agenda("2026-04-20"),
        [session("reference:kept", "15:25", "W8E-E207")]
    );

    // An exam replaces the weekly class of its day too, unless the person
    // marked that session as running.
    let kinds = |date| {
        agenda(date)
            .into_iter()
            .map(|block| block.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds("2026-04-27"), [OccurrenceKind::Exam]);
    assert_eq!(
        kinds("2026-05-11"),
        [OccurrenceKind::Course, OccurrenceKind::Exam]
    );

    // The exam period is not a day without classes when something is on.
    let days = days_between(&data, exam_week_monday, "2026-06-02");
    assert_eq!(
        days.iter()
            .map(|day| (day.no_classes, day.calendar_notice.is_some()))
            .collect::<Vec<_>>(),
        [(false, true), (true, true)]
    );

    let views = exam_views(&data, &SchoolReads::fixture(&data), "2026-1Q");
    assert_eq!(views.iter().filter(|view| view.kind == "class").count(), 4);
    let detail = course_detail(&data, &SchoolReads::fixture(&data), "course");
    // The course page lists exams apart from the exam-week classes.
    assert_eq!(detail.exams.len() + detail.exam_classes.len(), 7);
    assert!(detail.exams.iter().all(|view| view.kind != "class"));
    assert!(detail.exam_classes.iter().all(|view| view.kind == "class"));
    // Right as the Monday exam ends: what is over leaves the course page, and
    // the lecture list moves it under the exams and classes still to come,
    // the latest first.
    let ended_at = parse_timestamp("2026-04-27T15:10:00+09:00").unwrap();
    let keys = |views: &[ExamView]| {
        views
            .iter()
            .map(|view| view.key.clone())
            .collect::<Vec<_>>()
    };
    let upcoming = detail.clone().without_ended(ended_at);
    assert_eq!(keys(&upcoming.exams), ["reference:edited-monday-exam"]);
    assert_eq!(keys(&upcoming.exam_classes), ["reference:exam-week"]);
    let groups = crate::views::lecture_list::lecture_list(
        &data,
        &SchoolReads::fixture(&data),
        "2026-1Q",
        ended_at,
    )
    .unwrap()
    .exam_groups;
    assert_eq!(groups.upcoming_keys, ["reference:edited-monday-exam"]);
    assert_eq!(groups.class_keys, ["reference:exam-week"]);
    assert_eq!(
        groups.ended_keys,
        [
            "reference:monday-exam",
            "reference:kept",
            "reference:extra",
            "reference:final",
            "reference:moved",
        ]
    );
    assert_eq!(
        upcoming_exams(
            &data,
            &SchoolReads::fixture(&data),
            parse_timestamp("2026-04-01T00:00:00+09:00").unwrap(),
            "2026-04-01",
            "2027-03-31",
        )
        .unwrap()
        .into_iter()
        .map(|(view, _)| view.id)
        .collect::<Vec<_>>(),
        ["final", "monday-exam", "edited-monday-exam"]
    );
    // Today's upcoming exams drop one the moment it ends.
    let upcoming_at = |now: &str| {
        upcoming_exams(
            &data,
            &SchoolReads::fixture(&data),
            parse_timestamp(now).unwrap(),
            "2026-04-13",
            "2027-03-31",
        )
        .unwrap()
        .into_iter()
        .map(|(view, _)| view.id)
        .collect::<Vec<_>>()
    };
    assert_eq!(
        upcoming_at("2026-04-13T15:09:00+09:00"),
        ["final", "monday-exam", "edited-monday-exam"]
    );
    assert_eq!(
        upcoming_at("2026-04-13T15:10:00+09:00"),
        ["monday-exam", "edited-monday-exam"]
    );
    assert!(exam_association(
        &data,
        &SchoolReads::fixture(&data),
        "reference:extra",
        Some("course")
    )
    .unwrap()
    .conflicts
    .iter()
    .all(|view| view.kind == "exam"));

    // Marking the published class as a quiz must not bring back the
    // cancelled weekly session it replaces.
    mark_session(&mut data, "reference:exam-week", "quiz");
    let days = days_between(&data, exam_week_monday, exam_week_monday);
    assert_eq!(
        days[0]
            .occurrences
            .iter()
            .map(|block| (block.key.as_str(), block.mark))
            .collect::<Vec<_>>(),
        [("reference:exam-week", Some(SessionMark::Quiz))]
    );

    // The timetable speaks for the weekly class only: a day the person added
    // and an intensive day stay beside it.
    let keys = |data: &Value, date: &str| {
        days_between(data, date, date)[0]
            .occurrences
            .iter()
            .map(|block| block.key.clone())
            .collect::<Vec<_>>()
    };
    data["courses"][0]["overrides"] = json!({"extraClasses":["2026-04-15"]});
    data["intensiveSchedules"] = stored_rows(
        "intensiveSchedules",
        json!([{
            "id":"camp","courseId":"course","from":"2026-04-15","to":"2026-04-15",
            "days":[{"date":"2026-04-15","periods":[3,4]}]
        }]),
    );
    convert(&mut data);
    assert_eq!(
        keys(&data, "2026-04-15"),
        [
            "course-extra-0850-1030-2026-04-15",
            "camp-2026-04-15",
            "reference:extra"
        ]
    );
    // The replaced class stays in the calendar as cancelled, so the person
    // can mark it as running; cancelled by them, it stays cancelled, and so
    // it does once they cancel the published exam.
    mark_session(&mut data, "course-weekly-0850-1030-2026-04-27", "cancelled");
    assert_eq!(
        keys(&data, "2026-04-27"),
        [
            "course-weekly-0850-1030-2026-04-27",
            "reference:monday-exam"
        ]
    );
    mark_session(&mut data, "reference:monday-exam", "cancelled");
    assert_eq!(
        keys(&data, "2026-04-27"),
        [
            "course-weekly-0850-1030-2026-04-27",
            "reference:monday-exam"
        ]
    );
}

#[test]
fn calendar_shows_usual_rooms_when_an_enrolled_course_has_an_exam_elsewhere() {
    let feed: Value = serde_json::from_str(include_str!(
        "../../../app-core/tests/fixtures/schedule/published-exams.json"
    ))
    .unwrap();
    let fluid_key = "2026-3Q-undergraduate-MEC.F201-final";
    let logic_key = "2026-3Q-undergraduate-CSC.T261-final";
    let entries = feed["entries"].as_array().unwrap();
    let mut data = workspace();
    data["exams"] = Value::Array(
        [fluid_key, logic_key]
            .into_iter()
            .map(|id| {
                let mut exam = entries
                    .iter()
                    .find(|exam| exam["id"] == id)
                    .unwrap_or_else(|| panic!("published exam {id} is missing from the fixture"))
                    .clone();
                exam["academicYear"] = feed["academicYear"].clone();
                stored("exams", exam)
            })
            .collect(),
    );
    data["currentTerm"] = json!("2026-3Q");
    let calendar: Value = serde_json::from_str(include_str!(
        "../../../app-core/tests/fixtures/subscriptions/data/2026/academic-calendar.json"
    ))
    .unwrap();
    let quarter = &calendar["quarters"]["3Q"];
    data["academicCalendar"] = json!([
        {
            "id":"calendar:2026:quarter-start:3Q","academicYear":2026,"quarter":"3Q",
            "type":"quarter-start","date":quarter["start"],
            "teachingRanges":calendar["teachingRanges"]["3Q"],
            "examRanges":calendar["examRanges"]["3Q"]
        },
        {"id":"calendar:2026:quarter-end:3Q","academicYear":2026,"quarter":"3Q","type":"quarter-end","date":quarter["end"]}
    ]);
    // Regular rooms and periods from the corresponding university syllabus entries:
    // https://syllabus.s.isct.ac.jp/courses/2026/2/0-902-321500-0-0/202601895?hl=en
    // https://syllabus.s.isct.ac.jp/courses/2026/4/0-904-342300-0-0/202602425?hl=en
    data["courses"] = courses(json!([
        {"id":"fluid","termId":"2026-3Q","code":"MEC.F201","title":"Fundamentals of Fluid Mechanics","meetings":[{"days":[4],"periods":[5,6,7,8],"room":"M-278"}]},
        {"id":"logic","termId":"2026-3Q","code":"CSC.T261","title":"Logic in Computer Science","meetings":[{"days":[2,5],"periods":[5,6],"room":"S2-203"}]}
    ]));
    data["memberships"] = stored_rows(
        "memberships",
        json!([
            {"id":"fluid-member","termId":"2026-3Q","courseId":"fluid","status":"registered","evidence":{"provider":"school"}},
            {"id":"logic-member","termId":"2026-3Q","courseId":"logic","status":"registered","evidence":{"provider":"school"}}
        ]),
    );
    let exam_on = |data: &Value, date, key| {
        days_between(data, date, date)
            .into_iter()
            .flat_map(|agenda| agenda.occurrences)
            .find(|block| block.key == key)
            .unwrap()
    };
    let fluid_on = |data: &Value| exam_on(data, "2026-11-26", fluid_key);
    let fluid = fluid_on(&data);
    assert_eq!(fluid.room, "W2-401,W2-402");
    assert_eq!(fluid.usual_room.as_deref(), Some("M-278"));

    // Without an exam room there is no change of location to flag.
    assert!(!SchoolReads::fixture(&data).rooms.elsewhere("", &["M-278"]));

    // The user's spelling of the regular room does not change whether it matches.
    data["courses"][1]["meetings"][0]["room"] = json!("Ｓ２－２０３");
    let logic = exam_on(&data, "2026-12-01", logic_key);
    assert!(logic.usual_room.is_none());

    let mut planned = data.clone();
    planned["memberships"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["courseId"] != "fluid");
    planned["planItems"] = stored_rows(
        "planItems",
        json!([{"id":"fluid-plan","courseId":"fluid","termId":"2026-3Q"}]),
    );
    let mut link = linked_exam_override(
        &planned,
        &SchoolReads::fixture(&planned),
        fluid_key,
        Some("fluid"),
    )
    .unwrap()
    .unwrap();
    link["id"] = json!(fluid_key);
    planned["scheduleOverrides"] = stored_rows("scheduleOverrides", json!([link]));
    let fluid = fluid_on(&planned);
    assert_eq!(fluid.planned, Some(true));
    assert!(fluid.usual_room.is_none());

    let mut marked = data.clone();
    mark_session(&mut marked, fluid_key, "cancelled");
    let fluid = fluid_on(&marked);
    assert_eq!(fluid.cancelled, Some(true));
    assert!(fluid.usual_room.is_none());
    mark_session(&mut marked, fluid_key, "class");
    let fluid = fluid_on(&marked);
    assert_eq!(fluid.kind, OccurrenceKind::Course);
    assert!(fluid.usual_room.is_none());

    // These are personal edits to the usual room. The published exam is unchanged.
    data["courses"][0]["meetings"][0]["room"] = json!("W2-401");
    assert_eq!(fluid_on(&data).usual_room.as_deref(), Some("W2-401"));
    let meetings = data["courses"][0]["meetings"].as_array_mut().unwrap();
    meetings.push(meeting(
        json!({"days":[5],"periods":[5,6,7,8],"room":"M-278"}),
    ));
    assert_eq!(
        fluid_on(&data).usual_room.as_deref(),
        Some("W2-401 / M-278")
    );

    data["courses"][0]["meetings"].as_array_mut().unwrap().pop();
    for usual_rooms in ["W2-401／W2-402", "W2-402；W2-401"] {
        data["courses"][0]["meetings"][0]["room"] = json!(usual_rooms);
        assert!(
            fluid_on(&data).usual_room.is_none(),
            "the usual rooms match the published exam rooms: {usual_rooms}"
        );
    }
    data["courses"][0]["meetings"][0]["room"] = json!("");
    assert!(fluid_on(&data).usual_room.is_none());
    data["intensiveSchedules"] = stored_rows(
        "intensiveSchedules",
        json!([{"id":"camp","courseId":"fluid","room":"M-278","days":[]}]),
    );
    assert_eq!(fluid_on(&data).usual_room.as_deref(), Some("M-278"));
}

#[test]
fn a_user_mark_decides_what_a_session_is() {
    let mut data = workspace();
    data["academicCalendar"][0]["examRanges"] = json!([{"start":"2026-05-28","end":"2026-06-09"}]);
    data["exams"] = json!([timetable_row("final", "exam", "2026-04-23", [3, 4])]);
    let agenda = |data: &Value, date| {
        resolve_day_agenda(data, "2026-1Q", date)
            .into_iter()
            .map(|block| (block.kind, block.cancelled))
            .collect::<Vec<_>>()
    };
    let calendar = |data: &Value, date: &str| {
        days_between(data, date, date)[0]
            .occurrences
            .iter()
            .map(|block| (block.kind, block.cancelled))
            .collect::<Vec<_>>()
    };
    // Weekly Monday 1-2: cancelled stays visible greyed in the calendar only.
    mark_session(&mut data, "course-weekly-0850-1030-2026-04-13", "cancelled");
    assert!(agenda(&data, "2026-04-13").is_empty());
    assert_eq!(
        calendar(&data, "2026-04-13"),
        [(OccurrenceKind::Course, Some(true))]
    );
    // A weekly session marked as an exam is an exam, and every exam list
    // carries it under the session's own key.
    mark_session(&mut data, "course-weekly-0850-1030-2026-04-20", "exam");
    assert_eq!(agenda(&data, "2026-04-20"), [(OccurrenceKind::Exam, None)]);
    let school = SchoolReads::fixture(&data);
    let now = parse_timestamp("2026-04-13T08:00:00+09:00").unwrap();
    let today = today::today_view(&data, &school, now).unwrap();
    let next = &today.upcoming[0].occurrence;
    assert_eq!(next.key, "course-weekly-0850-1030-2026-04-20");
    assert_eq!(next.kind, OccurrenceKind::Exam);
    assert_eq!(next.term_id.as_deref(), Some("2026-1Q"));
    let listed = |data: &Value| {
        exam_views(data, &SchoolReads::fixture(data), "2026-1Q")
            .into_iter()
            .map(|view| (view.key, view.kind, view.origin, view.course_id))
            .collect::<Vec<_>>()
    };
    let session = |key: &str, kind: &str| {
        (
            key.to_string(),
            kind.to_string(),
            "session".to_string(),
            Some("course".to_string()),
        )
    };
    assert!(listed(&data).contains(&session("course-weekly-0850-1030-2026-04-20", "exam")));
    assert_eq!(
        course_detail(&data, &SchoolReads::fixture(&data), "course")
            .exams
            .iter()
            .filter(|view| view.origin == "session")
            .count(),
        1
    );
    // A quiz is an exam block of its own kind; Today counts it unless the
    // user switched quizzes off.
    mark_session(&mut data, "course-weekly-0850-1030-2026-04-27", "quiz");
    let quiz = resolve_day_agenda(&data, "2026-1Q", "2026-04-27");
    assert_eq!(
        quiz.iter()
            .map(|block| (block.kind, block.quiz))
            .collect::<Vec<_>>(),
        [(OccurrenceKind::Exam, Some(true))]
    );
    assert!(listed(&data).contains(&session("course-weekly-0850-1030-2026-04-27", "quiz")));
    let upcoming = |data: &Value| {
        upcoming_exams(
            data,
            &SchoolReads::fixture(data),
            parse_timestamp("2026-04-01T00:00:00+09:00").unwrap(),
            "2026-04-01",
            "2027-03-31",
        )
        .unwrap()
        .into_iter()
        .map(|(view, _)| view.key)
        .collect::<Vec<_>>()
    };
    assert_eq!(
        upcoming(&data),
        [
            "course-weekly-0850-1030-2026-04-20",
            "reference:final",
            "course-weekly-0850-1030-2026-04-27"
        ]
    );
    data["settings"]["notifications"]["quizzes"] = json!(false);
    assert!(!upcoming(&data).contains(&"course-weekly-0850-1030-2026-04-27".to_string()));
    data["settings"]["notifications"]["quizzes"] = json!(true);
    // Clicking the checked mark again returns the session to its sources:
    // the record goes, so a later calendar change still reaches it.
    mark_session(&mut data, "course-weekly-0850-1030-2026-04-27", "class");
    assert!(!data["sessionRecords"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["target"]["slot"]["date"] == "2026-04-27"));
    assert_eq!(
        agenda(&data, "2026-04-27"),
        [(OccurrenceKind::Course, None)]
    );
    // A marked session moved to another day keeps its mark there; the move
    // is an old-format record, converted.
    data["scheduleOverrides"]
        .as_array_mut()
        .unwrap()
        .push(stored("scheduleOverrides", json!({"id":"moved","targetKey":"course-weekly-0-2026-04-20","targetKind":"course","date":"2026-04-21","hidden":false})));
    convert(&mut data);
    assert_eq!(agenda(&data, "2026-04-21"), [(OccurrenceKind::Exam, None)]);
    assert!(exam_views(&data, &SchoolReads::fixture(&data), "2026-1Q")
        .iter()
        .any(|view| view.key == "course-weekly-0850-1030-2026-04-20"
            && view.date == "2026-04-21"
            && view.source.date == "2026-04-20"
            && view.edited));
    // Deleting the exam drops only the mark: the class stays on its new day,
    // and marking it again brings the exam back.
    let school = SchoolReads::fixture(&data);
    let done = occurrence::session_write(
        &data,
        &school,
        "course-weekly-0850-1030-2026-04-20",
        occurrence::SessionChange::Unmark,
    )
    .unwrap();
    store_session(&mut data, &done);
    assert_eq!(
        agenda(&data, "2026-04-21"),
        [(OccurrenceKind::Course, None)]
    );
    assert!(!listed(&data)
        .iter()
        .any(|row| row.0 == "course-weekly-0850-1030-2026-04-20"));
    // Unmarked, the class takes no exam fields.
    let school = SchoolReads::fixture(&data);
    let exam_room = |room: &str| {
        occurrence::SessionChange::Exam(ExamCorrection {
            date: None,
            start_time: None,
            end_time: None,
            room: Some(room.into()),
        })
    };
    let key = "course-weekly-0850-1030-2026-04-20";
    assert!(occurrence::session_write(&data, &school, key, exam_room("EXAM-HALL")).is_err());
    mark_session(&mut data, key, "exam");
    assert_eq!(agenda(&data, "2026-04-21"), [(OccurrenceKind::Exam, None)]);
    // The exam's own room stays with the exam: the class keeps its room once
    // the mark goes.
    let room = |data: &Value| {
        days_between(data, "2026-04-21", "2026-04-21")[0].occurrences[0]
            .room
            .clone()
    };
    let class_room = room(&data);
    let school = SchoolReads::fixture(&data);
    let done = occurrence::session_write(&data, &school, key, exam_room("EXAM-HALL")).unwrap();
    store_session(&mut data, &done);
    assert_eq!(room(&data), "EXAM-HALL");
    let school = SchoolReads::fixture(&data);
    let done =
        occurrence::session_write(&data, &school, key, occurrence::SessionChange::Unmark).unwrap();
    store_session(&mut data, &done);
    let block = &days_between(&data, "2026-04-21", "2026-04-21")[0].occurrences[0];
    assert_eq!(
        (block.kind, block.room.as_str()),
        (OccurrenceKind::Course, class_room.as_str())
    );
    mark_session(&mut data, key, "exam");
    // A session marked as an exam before the timetable lists it: the
    // published exam then shows for it; the mark stays and counts again once
    // that exam leaves the timetable.
    mark_session(&mut data, "course-weekly-0850-1030-2026-05-11", "exam");
    data["exams"].as_array_mut().unwrap().push(timetable_row(
        "monday",
        "exam",
        "2026-05-11",
        [1, 2],
    ));
    assert_eq!(agenda(&data, "2026-05-11"), [(OccurrenceKind::Exam, None)]);
    assert!(!listed(&data)
        .iter()
        .any(|row| row.0 == "course-weekly-0850-1030-2026-05-11"));
    let monday = data["exams"].as_array_mut().unwrap().pop().unwrap();
    assert!(listed(&data).contains(&session("course-weekly-0850-1030-2026-05-11", "exam")));
    data["exams"].as_array_mut().unwrap().push(monday);
    // The exam period cancels the weekly session; it stays in the calendar
    // so the person can say it runs.
    assert!(agenda(&data, "2026-06-01").is_empty());
    assert_eq!(
        calendar(&data, "2026-06-01"),
        [(OccurrenceKind::Course, Some(true))]
    );
    mark_session(&mut data, "course-weekly-0850-1030-2026-06-01", "class");
    assert_eq!(
        agenda(&data, "2026-06-01"),
        [(OccurrenceKind::Course, None)]
    );
    assert!(
        data["sessionRecords"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["target"]["slot"]["date"] == "2026-06-01"
                && row["mark"]["mine"] == "class")
    );
    let days = days_between(&data, "2026-06-01", "2026-06-08");
    assert!(!days[0].no_classes);
    assert!(days[7].no_classes);
    assert_eq!(
        days[7]
            .occurrences
            .iter()
            .map(|block| (block.kind, block.cancelled))
            .collect::<Vec<_>>(),
        [(OccurrenceKind::Course, Some(true))]
    );
    // Moved to another day, the session takes place there.
    data["scheduleOverrides"].as_array_mut().unwrap().push(stored("scheduleOverrides", json!({"id":"moved-out","targetKey":"course-weekly-0-2026-06-08","targetKind":"course","date":"2026-06-09","hidden":false})));
    convert(&mut data);
    assert!(calendar(&data, "2026-06-08").is_empty());
    assert_eq!(
        calendar(&data, "2026-06-09"),
        [(OccurrenceKind::Course, None)]
    );

    // Exam-timetable rows: cancel, turn into a class, then back to the source.
    mark_session(&mut data, "reference:final", "cancelled");
    assert!(agenda(&data, "2026-04-23").is_empty());
    assert_eq!(
        calendar(&data, "2026-04-23"),
        [(OccurrenceKind::Exam, Some(true))]
    );
    assert!(!upcoming(&data).contains(&"reference:final".to_string()));
    mark_session(&mut data, "reference:final", "class");
    assert_eq!(
        agenda(&data, "2026-04-23"),
        [(OccurrenceKind::Course, None)]
    );
    mark_session(&mut data, "reference:final", "exam");
    assert!(!data["scheduleOverrides"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["targetKey"] == "reference:final"));
    assert_eq!(agenda(&data, "2026-04-23"), [(OccurrenceKind::Exam, None)]);
    assert!(marked_session_override(
        &data,
        &SchoolReads::fixture(&data),
        "reference:final",
        "maybe"
    )
    .is_err());

    // Whatever the calendar makes of the weekly class, the person's change
    // has the last word. An exam takes place on a holiday, on its own day
    // and at its own time when it has them.
    data["academicCalendar"].as_array_mut().unwrap().extend([
        json!({"id":"off","date":"2026-05-04","type":"holiday"}),
        json!({"id":"tuesdays","date":"2026-05-18","type":"replacement","replacementDay":2}),
    ]);
    // The old format names the session by its meeting's position.
    let change = |data: &mut Value, key: &str, mut fields: Value| {
        let key = key.replace("-weekly-0850-1030-", "-weekly-0-");
        let key = key.as_str();
        let rows = data["scheduleOverrides"].as_array_mut().unwrap();
        rows.retain(|row| row["targetKey"] != key);
        fields["id"] = json!(key);
        fields["targetKey"] = json!(key);
        rows.push(stored("scheduleOverrides", fields));
        convert(data);
    };
    let holiday = "course-weekly-0850-1030-2026-05-04";
    mark_session(&mut data, holiday, "exam");
    assert_eq!(agenda(&data, "2026-05-04"), [(OccurrenceKind::Exam, None)]);
    let own = json!({"date":"2026-05-07","startTime":"14:00","endTime":"15:00"});
    change(&mut data, holiday, json!({"mark":"exam","exam":own}));
    assert!(calendar(&data, "2026-05-04").is_empty());
    let exam = &resolve_day_agenda(&data, "2026-1Q", "2026-05-07")[0];
    assert_eq!(
        (exam.kind, exam.start_time.as_str()),
        (OccurrenceKind::Exam, "14:00")
    );
    // A time that cannot be read leaves the exam on the class's day.
    let unread = json!({"date":"2026-05-07","startTime":"25:00"});
    change(&mut data, holiday, json!({"mark":"exam","exam":unread}));
    assert_eq!(agenda(&data, "2026-05-04"), [(OccurrenceKind::Exam, None)]);
    assert!(agenda(&data, "2026-05-07").is_empty());
    // A Monday class gives way to the Tuesday timetable unless the person
    // said it runs; any other mark on it waits for its day to come back.
    let replaced = "course-weekly-0850-1030-2026-05-18";
    assert!(calendar(&data, "2026-05-18").is_empty());
    change(&mut data, replaced, json!({"mark":"exam"}));
    assert!(calendar(&data, "2026-05-18").is_empty());
    change(&mut data, replaced, json!({"mark":"class"}));
    assert_eq!(
        agenda(&data, "2026-05-18"),
        [(OccurrenceKind::Course, None)]
    );
    // A class both moved and cancelled is cancelled on its new day, and a
    // hidden one is on no day.
    let last = "course-weekly-0850-1030-2026-05-25";
    change(
        &mut data,
        last,
        json!({"date":"2026-05-26","mark":"cancelled"}),
    );
    assert!(calendar(&data, "2026-05-25").is_empty());
    assert_eq!(
        calendar(&data, "2026-05-26"),
        [(OccurrenceKind::Course, Some(true))]
    );
    change(&mut data, last, json!({"date":"2026-05-26","hidden":true}));
    assert!(calendar(&data, "2026-05-25").is_empty());
    assert!(calendar(&data, "2026-05-26").is_empty());
    // An added day and an intensive day take the same changes.
    data["courses"][0]["overrides"] = json!({"extraClasses":["2026-05-20"]});
    data["intensiveSchedules"] = stored_rows(
        "intensiveSchedules",
        json!([{
            "id":"camp","courseId":"course","from":"2026-05-21","to":"2026-05-22",
            "days":[{"date":"2026-05-21","periods":[3,4]},{"date":"2026-05-22","periods":[3,4]}]
        }]),
    );
    mark_session(&mut data, "course-extra-0850-1030-2026-05-20", "cancelled");
    assert_eq!(
        calendar(&data, "2026-05-20"),
        [(OccurrenceKind::Course, Some(true))]
    );
    mark_session(&mut data, "camp-2026-05-21", "exam");
    assert_eq!(agenda(&data, "2026-05-21"), [(OccurrenceKind::Exam, None)]);
    change(
        &mut data,
        "camp-2026-05-22",
        json!({"date":"2026-05-23","periods":[5,6]}),
    );
    assert!(calendar(&data, "2026-05-22").is_empty());
    let moved = &resolve_day_agenda(&data, "2026-1Q", "2026-05-23")[0];
    assert_eq!(
        (moved.key.as_str(), moved.start_time.as_str()),
        ("camp-2026-05-22", "13:30")
    );
}

#[test]
fn a_correction_survives_timetable_changes_and_flags_the_ones_it_hides() {
    let mut data = workspace();
    let row = |id: &str, date: &str| timetable_row(id, "exam", date, [3, 4]);
    data["exams"] = json!([row("final", "2026-04-23")]);
    let applied = |data: &Value, key: &str| {
        let school = SchoolReads::fixture(data);
        let stored = effective_change(data, &school, key).unwrap();
        stored.map(|stored| stored.row["id"].clone())
    };
    let save = |data: &mut Value, key: &str, change: Option<Value>| {
        let replaced = applied(data, key);
        let rows = data["scheduleOverrides"].as_array_mut().unwrap();
        rows.retain(|existing| replaced.as_ref() != Some(&existing["id"]));
        if let Some(mut change) = change {
            change["id"] = json!(format!("override:{key}"));
            rows.push(stored("scheduleOverrides", change));
        }
    };
    let correct = |data: &mut Value, key: &str, date: &str| {
        let change = corrected_exam_override(
            data,
            &SchoolReads::fixture(data),
            key,
            ExamCorrection {
                date: Some(date.into()),
                ..Default::default()
            },
        )
        .unwrap();
        save(data, key, change);
    };
    let view = |data: &Value| {
        exam_views(data, &SchoolReads::fixture(data), "2026-1Q")
            .into_iter()
            .next()
            .unwrap()
    };
    // The student hears in class that the exam moved to the 24th.
    correct(&mut data, "reference:final", "2026-04-24");
    assert_eq!(view(&data).date, "2026-04-24");
    assert!(view(&data).conflict.is_none());
    // A refresh that leaves the date alone, or changes a field the student
    // did not correct, keeps the correction without a conflict.
    data["exams"][0]["room"] = json!({"ja":"W9-321"});
    assert_eq!(
        (view(&data).date, view(&data).room),
        ("2026-04-24".to_string(), "W9-321".to_string())
    );
    assert!(view(&data).conflict.is_none());
    // The office catches up: nothing to resolve.
    data["exams"][0]["date"] = json!("2026-04-24");
    assert!(view(&data).conflict.is_none());
    assert!(!view(&data).edited);
    // The office moves it again: the student's date stays, with a conflict
    // on the view and on the calendar block.
    data["exams"][0]["date"] = json!("2026-04-27");
    let moved = view(&data);
    assert_eq!(
        (moved.date.as_str(), moved.source.date.as_str()),
        ("2026-04-24", "2026-04-27")
    );
    assert_eq!(moved.conflict.unwrap().base.date, "2026-04-23");
    let block = resolve_day_agenda(&data, "2026-1Q", "2026-04-24");
    assert_eq!(block[0].source_changed, Some(true));
    // Asked for that day alone, the calendar finds the exam the school
    // publishes on another, and none on the school's day.
    let exams_on = |data: &Value, date: &str| {
        let day = days_between(data, date, date).remove(0);
        let exams = day.occurrences.into_iter();
        exams
            .filter(|block| block.key.starts_with("reference:"))
            .map(|block| block.key)
            .collect::<Vec<_>>()
    };
    assert_eq!(exams_on(&data, "2026-04-24"), ["reference:final"]);
    assert!(exams_on(&data, "2026-04-27").is_empty());
    // Marking the exam keeps the conflict; only editing the schedule decides.
    let marked = marked_session_override(
        &data,
        &SchoolReads::fixture(&data),
        "reference:final",
        "quiz",
    )
    .unwrap();
    save(&mut data, "reference:final", marked);
    assert!(view(&data).conflict.is_some());
    // "Keep mine": saving the student's date again records today's source.
    correct(&mut data, "reference:final", "2026-04-24");
    assert!(view(&data).conflict.is_none());
    assert_eq!(view(&data).kind, "quiz");

    // The timetable renames the row when the exam moves. The correction
    // follows the one row of the same quarter, code and kind, as a conflict.
    data["exams"] = json!([row("final-renamed", "2026-05-01")]);
    let renamed = view(&data);
    assert_eq!(
        (
            renamed.key.as_str(),
            renamed.date.as_str(),
            renamed.kind.as_str()
        ),
        ("reference:final-renamed", "2026-04-24", "quiz")
    );
    assert!(renamed.conflict.is_some_and(|conflict| !conflict.removed));
    assert_eq!(exams_on(&data, "2026-04-24"), ["reference:final-renamed"]);
    assert_eq!(
        applied(&data, "reference:final-renamed"),
        Some(json!("override:reference:final"))
    );
    // Saving moves the correction to the new key ("use the published date").
    correct(&mut data, "reference:final-renamed", "2026-05-01");
    assert!(data["scheduleOverrides"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["targetKey"] != "reference:final"));
    assert_eq!(view(&data).date, "2026-05-01");
    assert!(view(&data).conflict.is_none());

    // Two candidate rows are a guess, never followed: the exam reads as
    // removed and keeps the student's values.
    correct(&mut data, "reference:final-renamed", "2026-05-02");
    data["exams"] = json!([row("a", "2026-05-08"), row("b", "2026-05-09")]);
    let removed = exam_views(&data, &SchoolReads::fixture(&data), "2026-1Q")
        .into_iter()
        .find(|view| view.key == "reference:final-renamed")
        .unwrap();
    assert_eq!(removed.date, "2026-05-02");
    assert!(removed.conflict.is_some_and(|conflict| conflict.removed));
    // Its correction remains searchable after both the official feed and
    // the course's placements are gone; the recorded base still names it.
    let mut without_sources = data.clone();
    for field in ["exams", "courses", "memberships"] {
        without_sources[field] = json!([]);
    }
    assert!(lecture_search(
        &without_sources,
        &SchoolReads::fixture(&without_sources),
        None,
        "CSC.T241",
    )
    .exam_keys
    .contains(&"reference:final-renamed".to_string()));
    // A removed exam can still be deleted from the schedule.
    let deleted = removed_exam_override(
        &data,
        &SchoolReads::fixture(&data),
        "reference:final-renamed",
    )
    .unwrap();
    save(&mut data, "reference:final-renamed", deleted);
    assert!(exam_views(&data, &SchoolReads::fixture(&data), "2026-1Q")
        .iter()
        .any(|view| view.key == "reference:final-renamed" && view.course_id.is_none()));
}

/// One course has one session in a time slot, in one state, however many
/// sources put one there (slotledger `kgtded`), as the exam weeks of real
/// data had it: dates added over the weekly sessions those weeks cancel, two
/// of them cancelled again, and the exam marked on one and moved onto
/// another. The calendar and the course page show the same one once the old
/// records are converted.
#[test]
fn a_course_has_one_session_per_slot_in_one_state() {
    let mut data = workspace();
    data["courses"][0]["meetings"] = meetings(json!([
        {"days":[1],"startTime":"15:25","endTime":"17:05","room":"W9-326"},
        {"days":[4],"startTime":"15:25","endTime":"17:05","room":"W9-326"}
    ]));
    // After the teaching weeks (to 05-27), in the old format.
    data["courses"][0]["overrides"] =
        json!({"extraClasses":["2026-05-28","2026-06-01","2026-06-04","2026-06-08"]});
    data["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([
            {"id":"off-0601","targetKey":"course-extra-2026-06-01","targetKind":"course","mark":"cancelled","hidden":false},
            {"id":"off-0604","targetKey":"course-extra-2026-06-04","targetKind":"course","mark":"cancelled","hidden":false},
            {"id":"exam-0608","targetKey":"course-extra-2026-06-08","targetKind":"course","mark":"exam","exam":{"date":"2026-06-04"},"hidden":false}
        ]),
    );
    let shown = |data: &Value, date: &str| {
        let days = days_between(data, date, date);
        let blocks = days[0].occurrences.iter();
        blocks
            .map(|block| (block.key.clone(), block.mark))
            .collect::<Vec<_>>()
    };
    let classes = |data: &Value, date: &str| {
        let school = SchoolReads::fixture(data);
        let classes = course_classes(data, &school, "course").unwrap();
        classes
            .into_iter()
            .filter(|class| class.date == date)
            .map(|class| (class.keys, class.status))
            .collect::<Vec<_>>()
    };
    let one = |key: &str, mark: SessionMark| vec![(key.to_owned(), Some(mark))];
    let class = |key: &str, status: ClassStatus| vec![(vec![key.to_owned()], status)];
    convert(&mut data);
    assert!(data["scheduleOverrides"].as_array().unwrap().is_empty());
    {
        // A date added over a cancelled session marks it as running.
        let running = "course-weekly-1525-1705-2026-05-28";
        assert_eq!(shown(&data, "2026-05-28"), one(running, SessionMark::Class));
        assert_eq!(
            classes(&data, "2026-05-28"),
            class(running, ClassStatus::Class)
        );
        // Cancelled again, it is the exam weeks' cancelled session: in the
        // calendar to mark as running, and not on the course page, which
        // leaves out what the school's calendar cancels.
        let off = "course-weekly-1525-1705-2026-06-01";
        assert_eq!(shown(&data, "2026-06-01"), one(off, SessionMark::Cancelled));
        assert!(classes(&data, "2026-06-01").is_empty());
        // The exam moved onto a session that does not take place takes its
        // slot alone, and leaves nothing on its own day.
        let exam = "course-weekly-1525-1705-2026-06-08";
        assert_eq!(shown(&data, "2026-06-04"), one(exam, SessionMark::Exam));
        assert_eq!(classes(&data, "2026-06-04"), class(exam, ClassStatus::Exam));
        assert!(shown(&data, "2026-06-08").is_empty());
    }
    // The person's mark on the slot's session is the slot's state.
    mark_session(&mut data, "course-weekly-1525-1705-2026-05-28", "cancelled");
    assert_eq!(
        shown(&data, "2026-05-28"),
        one("course-weekly-1525-1705-2026-05-28", SessionMark::Cancelled)
    );
    // An exam of the timetable the person cancelled holds its slot cancelled
    // in every view: the weekly class it replaced does not come back beside
    // it, nor alone where cancelled sessions are left out.
    data["exams"] = json!([timetable_row("final", "exam", "2026-05-25", [7, 8])]);
    mark_session(&mut data, "reference:final", "cancelled");
    assert_eq!(
        shown(&data, "2026-05-25"),
        one("reference:final", SessionMark::Cancelled)
    );
    let school = SchoolReads::fixture(&data);
    let held = timetable::calendar_between_with_options(
        &data,
        &school,
        "2026-05-25",
        "2026-05-25",
        false,
        false,
    )
    .unwrap();
    assert!(held[0].occurrences.is_empty());
}

#[test]
fn reminders_follow_marks_exam_week_classes_and_timetable_exams() {
    let mut data = workspace();
    data["academicCalendar"][0]["examRanges"] = json!([{"start":"2026-05-28","end":"2026-06-09"}]);
    data["settings"]["notifications"] = json!({"classes":true,"exams":true,"classLeadMinutes":10,"examLeadMinutes":60,"assignments":false});
    data["exams"] = json!([
        timetable_row("week-class", "class", "2026-05-28", [5, 6]),
        timetable_row("final", "exam", "2026-05-29", [3, 4]),
        timetable_row("dropped", "exam", "2026-06-02", [3, 4]),
    ]);
    for (key, mark) in [
        ("course-weekly-0850-1030-2026-04-13", "cancelled"),
        ("course-weekly-0850-1030-2026-04-20", "exam"),
        ("course-weekly-0850-1030-2026-05-11", "quiz"),
        ("course-weekly-0850-1030-2026-06-01", "class"),
        ("reference:dropped", "cancelled"),
    ] {
        mark_session(&mut data, key, mark);
    }
    let now = DateTime::parse_from_rfc3339("2026-04-12T00:00:00+09:00").unwrap();
    let horizon = DateTime::parse_from_rfc3339("2026-06-03T00:00:00+09:00").unwrap();
    let plan = notification_plan(&data, &SchoolReads::fixture(&data), now, horizon).unwrap();
    let items: Vec<_> = plan
        .items
        .iter()
        .map(|item| {
            (
                item.at.as_str(),
                matches!(item.priority, NotificationPriority::Exam),
            )
        })
        .collect();
    // The quiz reminds as an exam, with the exam lead.
    assert!(items.contains(&("2026-05-11T07:50:00+09:00", true)));
    // Weekly Mondays from 04-27 to 05-25 remind as classes; 04-13 is
    // cancelled and 04-20 is an exam with the exam lead.
    assert!(!items.iter().any(|item| item.0.starts_with("2026-04-13")));
    assert!(items.contains(&("2026-04-20T07:50:00+09:00", true)));
    assert!(items.contains(&("2026-04-27T08:40:00+09:00", false)));
    // The timetable's exam-week class is a class; its final is an exam.
    assert!(items.contains(&("2026-05-28T13:20:00+09:00", false)));
    assert!(items.contains(&("2026-05-29T09:45:00+09:00", true)));
    // The exam period stops the weekly class, unless the user says it runs;
    // a timetable exam the user cancelled never reminds.
    assert!(items.contains(&("2026-06-01T08:40:00+09:00", false)));
    assert!(!items.iter().any(|item| item.0.starts_with("2026-06-02")));
    assert_eq!(
        items.iter().filter(|item| item.1).count(),
        3,
        "only the marked exam, the quiz and the timetable final remind as exams"
    );
    // With quizzes off, the quiz reminds as its class.
    data["settings"]["notifications"]["quizzes"] = json!(false);
    let quiz_off = notification_plan(&data, &SchoolReads::fixture(&data), now, horizon).unwrap();
    assert!(quiz_off
        .items
        .iter()
        .any(|item| item.at == "2026-05-11T08:40:00+09:00"
            && matches!(item.priority, NotificationPriority::Class)));
    data["settings"]["notifications"]["quizzes"] = json!(true);
    // Turning exams off keeps the exam-week class, a class reminder.
    data["settings"]["notifications"]["exams"] = json!(false);
    let classes_only =
        notification_plan(&data, &SchoolReads::fixture(&data), now, horizon).unwrap();
    assert!(classes_only
        .items
        .iter()
        .all(|item| matches!(item.priority, NotificationPriority::Class)));
    assert!(classes_only
        .items
        .iter()
        .any(|item| item.at == "2026-05-28T13:20:00+09:00"));
}

#[test]
fn timetable_year_labels_every_week_with_its_quarter() {
    let mut data = workspace();
    let calendar = data["academicCalendar"].as_array_mut().unwrap();
    calendar[0]["examRanges"] = json!([{"start":"2026-06-03","end":"2026-06-09"}]);
    calendar.push(json!({"id":"calendar:2026:quarter-start:2Q","academicYear":2026,"quarter":"2Q","date":"2026-06-10","type":"quarter-start","label":{"en":"start"}}));
    calendar.push(json!({"id":"calendar:2026:quarter-end:2Q","academicYear":2026,"quarter":"2Q","date":"2026-08-05","type":"quarter-end","label":{"en":"end"}}));

    let year = calendar::timetable_year(&data, 2026).unwrap();
    let week = |monday: &str| {
        year.weeks
            .iter()
            .find(|week| week.monday == monday)
            .map(|week| (week.term.as_deref(), week.week, week.exams))
            .unwrap()
    };
    // April 1 is a Wednesday: the year starts on its Monday and ends with
    // the week holding March 31.
    assert_eq!(year.weeks.first().unwrap().monday, "2026-03-30");
    assert_eq!(year.weeks.last().unwrap().monday, "2027-03-29");
    assert_eq!(week("2026-03-30"), (None, None, false));
    // Counted as Today counts: the week of the quarter's first day is week 1.
    assert_eq!(week("2026-04-06"), (Some("2026-1Q"), Some(1), false));
    assert_eq!(week("2026-04-13"), (Some("2026-1Q"), Some(2), false));
    assert_eq!(week("2026-06-01"), (Some("2026-1Q"), Some(9), true));
    // A week shared by two quarters is the later one's week 1 (Today says
    // 1Q week 10 until the Tuesday), and the earlier one's exams still mark it.
    assert_eq!(week("2026-06-08"), (Some("2026-2Q"), Some(1), true));
    assert_eq!(week("2026-06-15"), (Some("2026-2Q"), Some(2), false));
    assert_eq!(week("2026-08-10"), (None, None, false));
    // Jumping to a quarter lands on its first teaching week; quarters without
    // known dates are left out rather than guessed.
    let quarters: Vec<_> = year
        .quarters
        .iter()
        .map(|quarter| (quarter.term.as_str(), quarter.first_week.as_str()))
        .collect();
    assert_eq!(
        quarters,
        [("2026-1Q", "2026-04-06"), ("2026-2Q", "2026-06-08")]
    );
    assert!(calendar::timetable_year(&data, 9999).is_err());
}

#[test]
fn timetable_axis_gives_every_period_one_row_and_lunch_half_a_row() {
    let axis = timetable_axis(&default_teaching_periods(), None, None).unwrap();
    let rows: Vec<_> = axis
        .rows
        .iter()
        .map(|row| (row.periods, row.top, row.bottom))
        .collect();
    assert_eq!(
        rows,
        [
            (Some([1, 2]), 0.0, 2.0),
            (Some([3, 4]), 2.0, 4.0),
            (None, 4.0, 4.5),
            (Some([5, 6]), 4.5, 6.5),
            (Some([7, 8]), 6.5, 8.5),
            (Some([9, 10]), 8.5, 10.5),
            (Some([11, 12]), 10.5, 12.5),
        ]
    );
    assert_eq!(axis.length, 12.5);
    let at = |clock: &str| {
        let (hour, minute) = clock.split_once(':').unwrap();
        axis.offset(hour.parse::<u32>().unwrap() * 60 + minute.parse::<u32>().unwrap())
    };
    // A class that ends at its block's end fills the cell: the 15-minute
    // break after it folds into the rule.
    assert_eq!(
        (at("08:50"), at("10:30"), at("10:40"), at("10:45")),
        (0.0, 2.0, 2.0, 2.0)
    );
    // Times inside a block, such as an exam, keep their proportion.
    assert_eq!(at("09:40"), 1.0);
    // Lunch maps into its band; the day's edges clamp.
    assert!((4.0..4.5).contains(&at("12:55")));
    assert_eq!((at("07:30"), at("22:00")), (0.0, 12.5));

    let broken = [TeachingPeriod {
        periods: [1, 2],
        start_time: "10:00".into(),
        end_time: "09:00".into(),
    }];
    assert!(timetable_axis(&broken, None, None).is_err());
    // A custom class outside the teaching day widens the axis at the edge
    // blocks' pace (50 minutes a row) instead of being cut off.
    let wide = timetable_axis(&default_teaching_periods(), Some("07:30"), Some("22:00")).unwrap();
    assert_eq!(wide.offset(7 * 60 + 30), 0.0);
    assert_eq!(wide.offset(8 * 60 + 50), 1.6);
    assert_eq!(wide.rows[0].top, 1.6);
    assert_eq!(wide.length, 1.6 + 12.5 + 1.5);
    assert_eq!(wide.offset(22 * 60), wide.length);
    // Times inside the teaching day leave it as it is.
    assert_eq!(
        timetable_axis(&default_teaching_periods(), Some("09:00"), Some("20:00")).unwrap(),
        axis
    );
}

/// The person's lesson marks decide where a course is: a mark for the class
/// it is recorded against (the next one here, as the last was not today)
/// wins over "last lesson with material", and once a later class has begun
/// the course is at the lesson after the mark.
#[test]
fn a_lesson_mark_decides_where_the_course_is() {
    let now = DateTime::parse_from_rfc3339("2026-11-24T12:00:00+09:00").unwrap();
    let mut marked = multi_quarter_workspace();
    marked["courses"][0]["offeringId"] = json!("202630001");
    marked["lmsCourses"] = json!([{"lmsId":9,"offeringId":"202630001","sections":[
        {"id":101,"number":1,"title":"第1回"},
        {"id":102,"number":2,"title":"第2回"},
        {"id":103,"number":3,"title":"第3回"}
    ]}]);
    marked["materials"] = json!([
        {"id":"s3","courseId":"multi","session":3,"sectionId":103,"module":"resource","title":"slides"}
    ]);
    let read = |data: &Value| {
        course_content(data, &SchoolReads::fixture(data), "multi", now)
            .unwrap()
            .unwrap()
    };
    let view = read(&marked);
    assert_eq!(view.class_at.as_deref(), Some("2026-12-07T08:50:00+09:00"));
    assert_eq!(view.current_section, Some(3));
    assert_eq!(view.lessons[0].section_id, Some(101));
    // The latest mark counts wherever it sits in the log, and a mark for a
    // section this course does not have is no mark.
    marked["courses"][0]["overrides"] = json!({"lessonLog":[
        {"occurrence":"2026-12-07T08:50:00+09:00","sectionId":101},
        {"occurrence":"2026-11-09T08:50:00+09:00","sectionId":103},
        {"occurrence":"2026-12-14T08:50:00+09:00","sectionId":999}
    ]});
    assert_eq!(read(&marked).current_section, Some(1));
    marked["courses"][0]["overrides"]["lessonLog"][0]["occurrence"] =
        json!("2026-11-16T08:50:00+09:00");
    assert_eq!(read(&marked).current_section, Some(2));
}

/// Search inside a course looks where a student reads: section titles and
/// text, item titles and bodies (a file's description too), and assignment
/// titles and descriptions, including the LMS text a shell shows for one.
/// A section whose own text matches brings everything in it.
#[test]
fn a_course_search_finds_sections_items_and_assignments() {
    let mut data = multi_quarter_workspace();
    data["courses"][0]["offeringId"] = json!("202630001");
    data["lmsCourses"] = json!([{"lmsId":9,"offeringId":"202630001","sections":[
        {"id":101,"number":1,"title":"第1回","bodyHtml":"<p>Parsers: an introduction</p>"},
        {"id":102,"number":2,"title":"第2回","bodyHtml":"<p>b</p>"},
        {"id":103,"number":3,"title":"第3回","bodyHtml":""}
    ]}]);
    data["materials"] = json!([
        {"id":"week1","courseId":"multi","sectionId":101,"module":"resource","title":"week1.pdf"},
        {"id":"reading","courseId":"multi","sectionId":102,"module":"page","title":"Reading","bodyHtml":"<p>Read the chapter on the <b>lexer</b>.</p>"},
        {"id":"slides","courseId":"multi","sectionId":102,"module":"resource","title":"slides","bodyHtml":"<p>About grammars</p>"},
        {"id":"task","courseId":"multi","sectionId":103,"module":"assign","cmid":55,"title":"Report","bodyHtml":"<p>Implement a tokenizer.</p>"}
    ]);
    data["assignments"] = stored_rows(
        "assignments",
        json!([
            {"id":"report","courseId":"multi","title":"Report 1","lmsCmid":55,"dueAt":"2026-12-10T23:59:00+09:00"},
            {"id":"bonus","courseId":"multi","title":"Bonus","details":"Optional extra credit"}
        ]),
    );
    let search = |data: &Value, text: &str| {
        let request: WorkspaceQuery =
            serde_json::from_value(json!({"kind":"courseSearch","courseId":"multi","query":text}))
                .unwrap();
        let WorkspaceQueryResult::CourseSearch(Some(found)) =
            query(data, &SchoolReads::fixture(data), request).unwrap()
        else {
            panic!("courseSearch expected")
        };
        (found.sections, found.material_ids, found.assignment_ids)
    };
    let strings = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    // The LMS description of an assignment, and its title.
    assert_eq!(
        search(&data, "tokenizer"),
        (vec![3], vec![], strings(&["report"]))
    );
    assert_eq!(
        search(&data, "report 1"),
        (vec![3], vec![], strings(&["report"]))
    );
    // A section's own text brings its items along.
    assert_eq!(
        search(&data, "parsers"),
        (vec![1], strings(&["week1"]), vec![])
    );
    // An inline page's body and a file's description, each on its own.
    assert_eq!(
        search(&data, "lexer"),
        (vec![2], strings(&["reading"]), vec![])
    );
    assert_eq!(
        search(&data, "grammars"),
        (vec![2], strings(&["slides"]), vec![])
    );
    // An assignment outside any section, by the notes on its row.
    assert_eq!(
        search(&data, "extra"),
        (vec![], vec![], strings(&["bonus"]))
    );
    // Nothing found is an empty answer, which shells word as such.
    assert_eq!(search(&data, "zebra"), (vec![], vec![], vec![]));
    // With a language filter on, the text it hides still finds its item.
    data["settings"]["lmsBilingualFilter"] = json!(true);
    data["settings"]["contentLanguage"] = json!("ja");
    data["materials"][1]["bodyHtml"] = json!(r#"<p lang="ja">字句解析</p><p lang="en">Lexer</p>"#);
    assert_eq!(
        search(&data, "lexer"),
        (vec![2], strings(&["reading"]), vec![])
    );
    let request: WorkspaceQuery =
        serde_json::from_value(json!({"kind":"courseSearch","courseId":"gone","query":"x"}))
            .unwrap();
    assert!(matches!(
        query(&data, &SchoolReads::fixture(&data), request).unwrap(),
        WorkspaceQueryResult::CourseSearch(None)
    ));
}

/// A new weekly event starts on the day it is added for, at the times of
/// the teaching periods it is added at (5–6限 when none), in the quarter
/// that day falls in; a stored one opens with what it holds and the version
/// its save is checked against.
#[test]
fn a_new_event_starts_on_its_day_periods_and_quarter() {
    let mut data = multi_quarter_workspace();
    data["events"] = stored_rows(
        "events",
        json!([
            {"id":"club","termId":"2026-3Q","days":[2,6],"title":"Club","room":"W8E","startTime":"18:00","endTime":"19:30","color":"#2a6f97","editVersion":"v7"},
            {"id":"gone","termId":"2026-3Q","days":[1],"title":"Gone","room":"","startTime":"18:00","endTime":"19:00","deletedAt":"2026-10-01T00:00:00Z"}
        ]),
    );
    let draft = |raw: Value| {
        let request: WorkspaceQuery = serde_json::from_value(raw).unwrap();
        match query(&data, &SchoolReads::fixture(&data), request) {
            Ok(WorkspaceQueryResult::NewEventDraft(draft)) => Ok(draft),
            Ok(_) => panic!("newEventDraft expected"),
            Err(error) => Err(error),
        }
    };
    // Today, a Thursday in 3Q: that weekday, the afternoon's first block.
    let today = draft(json!({"kind":"newEventDraft","date":"2026-10-15"})).unwrap();
    assert_eq!(
        today,
        NewEventDraft {
            term_id: Some("2026-3Q".into()),
            days: vec![4],
            start_time: "13:30".into(),
            end_time: "15:10".into(),
        }
    );
    // A dated cell in 4Q spanning two blocks, and an undated column's day.
    let cell = draft(json!({"kind":"newEventDraft","date":"2026-12-07","periods":[3,6]})).unwrap();
    assert_eq!(
        (
            cell.term_id.as_deref(),
            cell.days,
            cell.start_time.as_str(),
            cell.end_time.as_str()
        ),
        (Some("2026-4Q"), vec![1], "10:45", "15:10")
    );
    let column = draft(json!({"kind":"newEventDraft","date":"2026-10-15","weekday":2})).unwrap();
    assert_eq!(column.days, [2]);
    assert!(draft(json!({"kind":"newEventDraft","date":"2026-10-15","weekday":8})).is_err());
    assert!(draft(json!({"kind":"newEventDraft","date":"2026-10-15","periods":[13,14]})).is_err());

    // The form saves what Core would save: the draft with a title can, and
    // each missing piece is named, the first that applies.
    let check = |title: &str, days: Value, start: &str, end: &str| {
        let request: WorkspaceQuery = serde_json::from_value(json!({
            "kind":"eventCheck","title":title,"days":days,"startTime":start,"endTime":end
        }))
        .unwrap();
        match query(&data, &SchoolReads::fixture(&data), request).unwrap() {
            WorkspaceQueryResult::EventCheck(check) => check.problem,
            _ => panic!("eventCheck expected"),
        }
    };
    let (start, end) = (today.start_time.as_str(), today.end_time.as_str());
    assert_eq!(check("Club", json!(today.days), start, end), None);
    assert_eq!(
        check("  ", json!([4]), start, end),
        Some(EventProblem::Title)
    );
    assert_eq!(
        check("Club", json!([]), start, end),
        Some(EventProblem::Days)
    );
    assert_eq!(
        check("Club", json!([4]), end, start),
        Some(EventProblem::Order)
    );
    assert_eq!(
        check("Club", json!([4]), start, start),
        Some(EventProblem::Order)
    );
    let request: WorkspaceQuery = serde_json::from_value(json!({
        "kind":"eventCheck","title":"Club","days":[4],"startTime":start,"endTime":end,"color":"red"
    }))
    .unwrap();
    assert!(matches!(
        query(&data, &SchoolReads::fixture(&data), request).unwrap(),
        WorkspaceQueryResult::EventCheck(EventCheck {
            problem: Some(EventProblem::Color)
        })
    ));

    let stored = |id: &str| {
        let request = WorkspaceQuery::EventDraft { id: id.into() };
        match query(&data, &SchoolReads::fixture(&data), request) {
            Ok(WorkspaceQueryResult::EventDraft(draft)) => Ok(draft),
            Ok(_) => panic!("eventDraft expected"),
            Err(error) => Err(error),
        }
    };
    let club = stored("club").unwrap();
    assert_eq!(
        (
            club.editing.id.as_str(),
            club.editing.version.as_str(),
            club.term_id.as_str(),
            club.title.as_str(),
            club.room.as_str(),
            club.days,
            club.start_time.as_str(),
            club.end_time.as_str(),
            club.color.as_str()
        ),
        (
            "club",
            "v7",
            "2026-3Q",
            "Club",
            "W8E",
            vec![2, 6],
            "18:00",
            "19:30",
            "#2a6f97"
        )
    );
    // A deleted event has no form to open.
    assert!(stored("gone").is_err());
}

/// Every class of the quarter that takes place is a lesson in order: a
/// holiday and a cancelled session are skipped, a replacement day counts,
/// and the classes after the teaching weeks are none. The 授業計画 table's
/// dates and the person's marks are anchors; each takes over from its own
/// class, a mark over the table on the same class.
#[test]
fn lessons_count_on_from_the_quarter_start_and_from_each_anchor() {
    let mut data = workspace();
    data["courses"][0]["offeringId"] = json!("202610001");
    let calendar = data["academicCalendar"].as_array_mut().unwrap();
    calendar.push(json!({"id":"golden-week","academicYear":2026,"date":"2026-05-04","type":"holiday","label":{"en":"Holiday"}}));
    calendar.push(json!({"id":"monday-on-thursday","academicYear":2026,"date":"2026-04-30","type":"replacement","replacementDay":1,"label":{"en":"Monday classes"}}));
    mark_session(&mut data, "course-weekly-0850-1030-2026-05-18", "cancelled");
    let mut sections = vec![
        json!({"id":200,"number":0,"title":"General","bodyHtml":concat!(
            "<table>",
            "<tr><td>第1回</td><td>4/13</td><td>Intro</td></tr>",
            "<tr><td>第2回</td><td>4月20日</td><td>Sets</td></tr>",
            "<tr><td>第3回</td><td>4/27</td><td>休講</td></tr>",
            "<tr><td>第4回</td><td>5/1</td><td>Not a class day</td></tr>",
            "<tr><td>第6回</td><td>2026/5/11</td><td>Graphs</td></tr>",
            "</table>"
        )}),
    ];
    sections.extend(
        (1..=8).map(|n| json!({"id":200 + n,"number":n,"title":format!("第{n}回"),"bodyHtml":""})),
    );
    data["lmsCourses"] = json!([{"lmsId":9,"offeringId":"202610001","sections":sections}]);
    let now = DateTime::parse_from_rfc3339("2026-05-12T12:00:00+09:00").unwrap();
    let read = |data: &Value| {
        course_content(data, &SchoolReads::fixture(data), "course", now)
            .unwrap()
            .unwrap()
    };
    let lessons = |view: &CourseContent| -> Vec<(String, String, String)> {
        view.classes
            .iter()
            .map(|class| {
                (
                    class.date.clone(),
                    class.label.clone().unwrap_or_default(),
                    class
                        .source
                        .map(|source| {
                            serde_json::to_value(source)
                                .unwrap()
                                .as_str()
                                .unwrap()
                                .to_owned()
                        })
                        .unwrap_or_default(),
                )
            })
            .collect()
    };
    let row = |date: &str, label: &str, source: &str| {
        (date.to_owned(), label.to_owned(), source.to_owned())
    };

    let view = read(&data);
    assert_eq!(
        lessons(&view),
        [
            row("2026-04-13", "1", "plan"),
            row("2026-04-20", "2", "plan"),
            row("2026-04-27", "3", "counted"),
            row("2026-04-30", "4", "counted"),
            row("2026-05-04", "", ""),
            row("2026-05-11", "6", "plan"),
            row("2026-05-18", "", ""),
            row("2026-05-25", "7", "counted"),
        ]
    );
    // The holiday and the cancelled class stay on the list without a lesson,
    // named for what closes them; the exam weeks after the teaching weeks
    // are no class days at all.
    let status = |view: &CourseContent, index: usize| view.classes[index].status;
    assert_eq!(status(&view, 4), ClassStatus::Closed);
    assert_eq!(view.classes[4].closed.as_deref(), Some("Holiday"));
    assert_eq!(status(&view, 6), ClassStatus::Cancelled);
    assert_eq!(view.classes[6].keys, ["course-weekly-0850-1030-2026-05-18"]);
    assert_eq!(view.classes[0].occurrence, "2026-04-13T08:50:00+09:00");
    assert!(view.classes[5].held && !view.classes[7].held);
    assert_eq!(view.class_from.as_deref(), Some("2026-04-07"));
    // The editor's view counts the days that take place against the
    // course's lessons, and Quick add offers the first exam-week Monday:
    // the next day the course meets after its last class day.
    let preview = |draft: &ClassDayDraft, edit: Option<ClassDayEdit>| {
        course_content::class_days(
            &data,
            &SchoolReads::fixture(&data),
            "course",
            draft,
            edit.as_ref(),
            now,
        )
        .unwrap()
        .unwrap()
    };
    let editor = preview(&Default::default(), None);
    assert_eq!((editor.held, editor.lessons), (6, Some(8)));
    assert!(!editor.too_many);
    assert_eq!(editor.quick_add.as_deref(), Some("2026-06-01"));
    assert!(editor.taken_dates.iter().any(|date| date == "2026-04-13"));
    // Core says what each day is: a closed or cancelled day neither meets
    // nor is a lesson, and both take the cancelled mark.
    for index in [4, 6] {
        let day = &editor.classes[index];
        assert!(!day.meets && !day.takes_place && !day.edited);
        assert_eq!(day.mark, SessionMark::Cancelled);
    }
    assert!(editor.classes[0].meets && editor.classes[0].takes_place);

    // The editor's changes are Core's: a tap cancels a lesson day, and a tap
    // back drops the change, so nothing is left to save.
    let first = editor.classes[0].occurrence.clone();
    let toggle = || {
        Some(ClassDayEdit::Toggle {
            occurrence: first.clone(),
        })
    };
    let cancelled = preview(&Default::default(), toggle());
    assert_eq!(cancelled.draft.marks.len(), 1);
    assert_eq!(cancelled.classes[0].status, ClassStatus::Cancelled);
    assert!(cancelled.classes[0].edited);
    assert_eq!(cancelled.held, 5);
    assert!(cancelled.unsaved && !editor.unsaved);
    assert_eq!(
        preview(&cancelled.draft, toggle()).draft,
        ClassDayDraft::default()
    );
    // An exam meets without being a lesson.
    let exam = preview(
        &Default::default(),
        Some(ClassDayEdit::Mark {
            occurrences: vec![first.clone()],
            mark: SessionMark::Exam,
        }),
    );
    let day = &exam.classes[0];
    assert!(day.meets && !day.takes_place);
    assert_eq!(day.mark, SessionMark::Exam);
    // Add takes a free day inside the quarters only; Remove takes an added
    // day away again.
    let add = |draft: &ClassDayDraft, date: &str| {
        preview(
            draft,
            Some(ClassDayEdit::Add {
                date: date.to_owned(),
            }),
        )
        .draft
    };
    let added = add(&Default::default(), "2026-05-13");
    assert_eq!(added.add, ["2026-05-13"]);
    assert_eq!(
        add(&Default::default(), "2026-04-13"),
        ClassDayDraft::default()
    );
    assert_eq!(
        add(&Default::default(), "2027-01-04"),
        ClassDayDraft::default()
    );
    let with_added = preview(&added, None);
    let new_day = with_added
        .classes
        .iter()
        .find(|day| day.date == "2026-05-13")
        .unwrap();
    assert!(new_day.edited && new_day.takes_place);
    let removed = preview(
        &added,
        Some(ClassDayEdit::Remove {
            occurrence: new_day.occurrence.clone(),
        }),
    );
    assert_eq!(removed.draft, ClassDayDraft::default());
    assert!(!view.class_at_today);
    assert_eq!(view.class_at.as_deref(), Some("2026-05-25T08:50:00+09:00"));
    assert_eq!(view.current_section, Some(6));
    assert!(view.marks.is_empty());

    // A mark on 4/27 counts on to 4/30; the table's 5/11 takes over again.
    // A mark on 5/11 itself wins over the table there.
    data["courses"][0]["overrides"] = json!({"lessonLog":[
        {"occurrence":"2026-04-27T08:50:00+09:00","sectionId":204},
        {"occurrence":"2026-05-11T08:50:00+09:00","sectionId":205}
    ]});
    let view = read(&data);
    assert_eq!(
        lessons(&view)[2..],
        [
            row("2026-04-27", "4", "marked"),
            row("2026-04-30", "5", "counted"),
            row("2026-05-04", "", ""),
            row("2026-05-11", "5", "marked"),
            row("2026-05-18", "", ""),
            row("2026-05-25", "6", "counted"),
        ]
    );
    assert_eq!(view.current_section, Some(5));
    assert_eq!(view.marks.len(), 2);

    // Classes past the last lesson have none; where the course is stays at
    // the last class that has one.
    data["courses"][0]["overrides"] = json!({"lessonLog":[
        {"occurrence":"2026-04-30T08:50:00+09:00","sectionId":208}
    ]});
    data["lmsCourses"][0]["sections"][0]["bodyHtml"] = json!("");
    let view = read(&data);
    assert_eq!(view.classes[3].label.as_deref(), Some("8"));
    // A bare number is the course's own lesson count, which shells word.
    assert_eq!(view.classes[3].label_number, Some(8));
    assert!(view.classes[5].section_id.is_none() && view.classes[5].source.is_none());
    assert_eq!(view.classes[5].label_number, None);
    assert_eq!(view.current_section, Some(8));

    // A class date the person added is a lesson in its order (no table or
    // mark is left, so lessons count from the quarter's start): the classes
    // after it count on by one. It meets at the course's usual time.
    data["courses"][0]["overrides"] = json!({"extraClasses":["2026-05-13"]});
    convert(&mut data);
    let view = read(&data);
    let added = view
        .classes
        .iter()
        .position(|class| class.date == "2026-05-13")
        .unwrap();
    assert_eq!(view.classes[added].status, ClassStatus::Added);
    assert_eq!(view.classes[added].start_time, view.classes[0].start_time);
    assert_eq!(
        view.classes[added].keys,
        ["course-extra-0850-1030-2026-05-13"]
    );
    assert_eq!(lessons(&view)[added], row("2026-05-13", "6", "counted"));
    assert_eq!(lessons(&view)[added + 2], row("2026-05-25", "7", "counted"));
}

/// A shell keeps a result until an event names a change in its `reads`, so
/// a query must list every change whose records alter its answer. Without
/// the fields a change feeds, a query that does not read it must answer the
/// same. On the wire an answer is tagged with its query's own kind.
#[test]
fn every_query_lists_the_changes_its_result_reads() {
    let mut data = phone_workspace();
    data["events"] = stored_rows(
        "events",
        json!([{"id":"event","termId":"2026-1Q","days":[1],"title":"Club","room":"","startTime":"18:00","endTime":"19:00"}]),
    );
    data["courses"].as_array_mut().unwrap().push(course(json!({"id":"planned","termId":"2026-1Q","title":"Planned","code":"CSC.T400","meetings":[{"days":[2],"startTime":"10:45","endTime":"12:25"}]})));
    data["planItems"] = stored_rows(
        "planItems",
        json!([{"id":"item","termId":"2026-1Q","courseId":"planned"}]),
    );
    data["exceptions"] =
        json!([{"id":"mine","date":"2026-04-20","type":"no-class","label":"Trip"}]);
    data["registrations"] = json!([{"id":"r","termId":"2026-1Q","code":"CSC.T241","credits":2}]);
    data["grades"] =
        json!([{"id":"g","termId":"2026-1Q","code":"CSC.T241","credits":2,"grade":"A"}]);
    let now = "2026-04-13T10:00:00+09:00";
    let queries = [
        json!({"kind":"workspaceOverview","term":"2026-1Q"}),
        json!({"kind":"planningWeek","term":"2026-1Q"}),
        json!({"kind":"timetableWeeks","monday":"2026-04-13","reach":1}),
        json!({"kind":"todayAgenda","date":null,"now":now}),
        json!({"kind":"taskView","now":now}),
        json!({"kind":"today","now":now}),
        json!({"kind":"assignmentBoard","now":now}),
        json!({"kind":"courseDetail","courseId":"course","now":now}),
        json!({"kind":"courseContent","courseId":"course","now":now}),
        json!({"kind":"lectureSearch","term":"2026-1Q","query":"slides"}),
        json!({"kind":"courseSearch","courseId":"course","query":"slides"}),
        json!({"kind":"newEventDraft","date":"2026-04-13","periods":[3,4]}),
        json!({"kind":"scheduledCourses","term":"2026-1Q"}),
        json!({"kind":"academicYear","year":2026}),
        json!({"kind":"classGroups","today":"2026-04-13"}),
        json!({"kind":"records","fields":["events","exceptions"]}),
    ];
    let answer = |data: &Value, request: &WorkspaceQuery| {
        serde_json::to_value(query(data, &SchoolReads::fixture(data), request.clone()).unwrap())
            .unwrap()
    };
    for raw in queries {
        let kind = raw["kind"].clone();
        let request: WorkspaceQuery = serde_json::from_value(raw).unwrap();
        let full = answer(&data, &request);
        assert!(
            full["kind"] == kind && full.get("value").is_some(),
            "{kind}"
        );
        for change in WorkspaceChange::ALL {
            if request.reads().contains(&change) {
                continue;
            }
            let Some(fields) = fed_fields(change) else {
                panic!("{request:?} must read {change:?}, which re-reads every field");
            };
            let mut without = data.clone();
            for field in fields {
                without.as_object_mut().unwrap().remove(field);
            }
            assert_eq!(
                answer(&without, &request),
                full,
                "{request:?} depends on {change:?} but does not read it"
            );
        }
    }
}

#[test]
fn the_month_rule_puts_january_to_march_in_the_previous_academic_year() {
    use chrono::{NaiveDate, TimeZone, Utc};
    let term = |y, m, d| Term::by_month(NaiveDate::from_ymd_opt(y, m, d).unwrap()).to_string();
    assert_eq!(term(2027, 3, 31), "2026-4Q");
    assert_eq!(term(2026, 4, 1), "2026-1Q");
    assert_eq!(term(2026, 5, 31), "2026-1Q");
    assert_eq!(term(2026, 6, 1), "2026-2Q");
    assert_eq!(term(2026, 9, 30), "2026-2Q");
    assert_eq!(term(2026, 10, 1), "2026-3Q");
    assert_eq!(term(2026, 11, 30), "2026-3Q");
    assert_eq!(term(2026, 12, 1), "2026-4Q");
    assert_eq!(term(2027, 1, 1), "2026-4Q");
    // 15:00 UTC on 31 March is already 1 April in Japan; a minute earlier
    // is still the last day of the previous academic year.
    let in_japan = |h, m| {
        let now = Utc.with_ymd_and_hms(2026, 3, 31, h, m, 0).unwrap();
        Term::by_month(japan_today(now)).to_string()
    };
    assert_eq!(in_japan(14, 59), "2025-4Q");
    assert_eq!(in_japan(15, 0), "2026-1Q");
    // The calendar's own year reading follows the same rule.
    assert_eq!(calendar::academic_year_of("2027-03-31").unwrap(), 2026);
    assert_eq!(calendar::academic_year_of("2026-04-01").unwrap(), 2026);
}

#[test]
fn calendar_uids_keep_unreserved_marks_and_escape_every_other_byte() {
    // Exported UIDs must not change between releases, or calendars that
    // imported an earlier export duplicate every event.
    assert_eq!(
        percent_encode("plan:2026-4Q/a_b.c!~*'(x) y–é"),
        "plan%3A2026-4Q%2Fa_b.c!~*'(x)%20y%E2%80%93%C3%A9"
    );
}

/// The desktop suites lay their pages out on this file instead of a copy of
/// the axis rules.
#[test]
fn the_desktop_suites_axis_is_cores() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/desktop/tests/harness/timetable-axis.json"
    );
    let axis = timetable_axis(&default_teaching_periods(), None, None).unwrap();
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    assert!(
        kept == serde_json::to_value(axis).unwrap(),
        "{file} is stale: take `axis` from `isctcomp query planning-week --term 2026-3Q` on an empty --data folder"
    );
}

/// An old change names its session by the meeting's position and not when
/// it was published, so it stays on the lesson the old format shows: the
/// meeting at that position now, even after a meeting is put before it. The
/// conversion moves nothing the person sees, leaves a correction of the exam
/// timetable and a change it cannot place where they are, and finds nothing
/// more to do when run again.
#[test]
fn an_old_change_stays_where_the_old_format_shows_it() {
    let mut w = workspace();
    let day = "2026-04-13";
    w["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([
            {"id":"user","targetKey":"course-weekly-0-2026-04-13","room":"my room"},
            {"id":"nowhere","targetKey":"course-weekly-5-2026-04-13","room":"lost"},
            {"id":"timetable","targetKey":"reference:final","targetKind":"exam","room":"W1"}
        ]),
    );
    let mut another = w["courses"][0]["meetings"][0].clone();
    another["startTime"] = json!("10:45");
    another["endTime"] = json!("12:25");
    w["courses"][0]["meetings"]
        .as_array_mut()
        .unwrap()
        .insert(0, another);
    let rooms = |w: &Value| {
        resolve_day_agenda(w, "2026-1Q", day)
            .into_iter()
            .map(|o| (o.start_time, o.room))
            .collect::<Vec<_>>()
    };
    convert(&mut w);
    let left: Vec<_> = w["scheduleOverrides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect();
    assert_eq!(left, ["nowhere", "timetable"]);
    assert_eq!(w["sessionRecords"].as_array().unwrap().len(), 1);
    assert_eq!(
        rooms(&w),
        [
            ("08:50".into(), "M-101".into()),
            ("10:45".into(), "my room".into())
        ]
    );
    let again =
        occurrence::convert_legacy_sessions(&w, &SchoolReads::fixture(&w), &Default::default())
            .unwrap();
    assert!(again.is_empty());
}
/// A session key names the lesson by its time, so a form opened before the
/// course's meetings are reordered still changes that lesson.
#[test]
fn a_form_opened_before_the_meetings_are_reordered_changes_its_own_lesson() {
    let mut w = workspace();
    let day = "2026-04-13";
    let old = resolve_day_agenda(&w, "2026-1Q", day).remove(0);
    let mut another = w["courses"][0]["meetings"][0].clone();
    another["startTime"] = json!("10:45");
    another["endTime"] = json!("12:25");
    w["courses"][0]["meetings"]
        .as_array_mut()
        .unwrap()
        .insert(0, another);
    let done = occurrence::session_write(
        &w,
        &SchoolReads::fixture(&w),
        &old.key,
        occurrence::SessionChange::Mark(SessionMark::Quiz),
    )
    .unwrap();
    store_session(&mut w, &done);
    let view = resolve_day_agenda(&w, "2026-1Q", day);
    assert_eq!(view.len(), 2);
    let quizzes: Vec<_> = view
        .iter()
        .filter(|o| o.quiz == Some(true))
        .map(|o| o.start_time.as_str())
        .collect();
    assert_eq!(quizzes, [old.start_time.as_str()]);
}
/// A room the school changes after the person set their own keeps theirs
/// and is flagged for them to decide.
#[test]
fn a_room_the_school_changes_under_the_persons_is_flagged() {
    let mut w = workspace();
    let day = "2026-04-13";
    let old = resolve_day_agenda(&w, "2026-1Q", day).remove(0);
    let done = occurrence::session_write(
        &w,
        &SchoolReads::fixture(&w),
        &old.key,
        occurrence::SessionChange::Room {
            room: "mine".to_string(),
            seen: None,
        },
    )
    .unwrap();
    store_session(&mut w, &done);
    w["courses"][0]["meetings"][0]["room"] = json!("changed");
    let now = resolve_day_agenda(&w, "2026-1Q", day).remove(0);
    // If a dedicated review channel is added, assert its room conflict here.
    assert_eq!(
        now.source_changed,
        Some(true),
        "room {} => mine => changed, actual room={} source_changed={:?} conflict={:?}",
        old.room,
        now.room,
        now.source_changed,
        now.conflict
    );
}
/// A lesson moved onto a day where its course already meets is read with
/// both days: the move waits, and the lesson stays where it was.
#[test]
fn a_lesson_moved_onto_a_held_one_is_decided_alike_on_both_days() {
    let mut w = workspace();
    let a = "2026-04-13";
    let b = "2026-04-20";
    let old = resolve_day_agenda(&w, "2026-1Q", a).remove(0);
    let dest = resolve_day_agenda(&w, "2026-1Q", b).remove(0);
    assert_ne!(dest.cancelled, Some(true));
    mark_session(&mut w, &old.key, "exam");
    let correction = exams::ExamCorrection {
        date: Some(b.to_owned()),
        room: None,
        start_time: None,
        end_time: None,
    };
    let done = occurrence::session_write(
        &w,
        &SchoolReads::fixture(&w),
        &old.key,
        occurrence::SessionChange::Exam(correction),
    )
    .unwrap();
    store_session(&mut w, &done);
    let both = [a, b].map(|date| {
        resolve_day_agenda(&w, "2026-1Q", date)
            .into_iter()
            .map(|o| (o.key, o.mark))
            .collect::<Vec<_>>()
    });
    assert!(
        both.iter().flatten().any(|(k, _)| k == &old.key),
        "source {} gone, both dates {:?}",
        old.key,
        both
    );
}
/// A published time that shifts under the person's change still names the
/// same lesson, for the next change too.
#[test]
fn a_lesson_whose_time_shifted_under_a_change_can_still_be_edited() {
    let mut w = workspace();
    let day = "2026-04-13";
    let old = resolve_day_agenda(&w, "2026-1Q", day).remove(0);
    let done = occurrence::session_write(
        &w,
        &SchoolReads::fixture(&w),
        &old.key,
        occurrence::SessionChange::Room {
            room: "mine".to_string(),
            seen: None,
        },
    )
    .unwrap();
    store_session(&mut w, &done);
    w["courses"][0]["meetings"][0]["startTime"] = json!("09:00");
    let now = resolve_day_agenda(&w, "2026-1Q", day).remove(0);
    assert_eq!(now.room, "mine");
    let r = occurrence::session_write(
        &w,
        &SchoolReads::fixture(&w),
        &now.key,
        occurrence::SessionChange::Mark(SessionMark::Quiz),
    );
    assert!(
        r.is_ok(),
        "read kept the room; editing same lesson failed: {:?}",
        r.err()
    );
}

/// The room form finds a lesson the person added as the agenda draws it.
#[test]
fn a_lesson_the_person_added_takes_a_room_of_its_own() {
    let mut w = workspace();
    let day = "2026-04-14";
    let draft = crate::schedule::lesson_plan::ClassDayDraft {
        add: vec![day.to_owned()],
        remove: vec![],
        marks: vec![],
    };
    let done =
        occurrence::class_days_write(&w, &SchoolReads::fixture(&w), "course", &draft).unwrap();
    store_session(&mut w, &done);
    let block = resolve_day_agenda(&w, "2026-1Q", day).remove(0);
    let r =
        crate::schedule::class_room::class_room(&w, &SchoolReads::fixture(&w).rooms, &block.key);
    assert!(
        r.is_ok(),
        "key={} editable={:?} error={:?}",
        block.key,
        block.room_editable,
        r.err()
    );
}

/// Two devices that add the same lesson make two records of one lesson,
/// which is edited as one.
#[test]
fn two_records_of_one_added_lesson_are_one_lesson_to_edit() {
    let mut w = workspace();
    let day = "2026-04-14";
    let draft = crate::schedule::lesson_plan::ClassDayDraft {
        add: vec![day.to_owned()],
        remove: vec![],
        marks: vec![],
    };
    let done =
        occurrence::class_days_write(&w, &SchoolReads::fixture(&w), "course", &draft).unwrap();
    store_session(&mut w, &done);
    store_session(&mut w, &done);
    let view = resolve_day_agenda(&w, "2026-1Q", day);
    assert_eq!(view.len(), 1);
    let r = occurrence::session_write(
        &w,
        &SchoolReads::fixture(&w),
        &view[0].key,
        occurrence::SessionChange::Mark(SessionMark::Quiz),
    );
    assert!(
        r.is_ok(),
        "two UUIDs but one lesson, key={} error={:?}",
        view[0].key,
        r.err()
    );
}

/// Unmarking clears the mark in the record that holds it, even when a later
/// record of the lesson holds only its room. Both changes start from the
/// same snapshot, as on two offline devices.
#[test]
fn a_mark_another_record_holds_is_cleared_there() {
    let w = workspace();
    let day = "2026-04-13";
    let old = resolve_day_agenda(&w, "2026-1Q", day).remove(0);
    let draft = |change| {
        occurrence::session_write(&w, &SchoolReads::fixture(&w), &old.key, change).unwrap()
    };
    let a = draft(occurrence::SessionChange::Mark(SessionMark::Quiz));
    let b = draft(occurrence::SessionChange::Room {
        room: "mine".into(),
        seen: None,
    });
    let mut merged = w.clone();
    store_session(&mut merged, &a);
    store_session(&mut merged, &b);
    let current = resolve_day_agenda(&merged, "2026-1Q", day).remove(0);
    assert_eq!(current.quiz, Some(true));
    assert_eq!(current.room, "mine");
    let clear = occurrence::session_write(
        &merged,
        &SchoolReads::fixture(&merged),
        &old.key,
        occurrence::SessionChange::Unmark,
    )
    .unwrap();
    let (put, delete) = clear.writes().unwrap();
    assert!(
        !put.is_empty() || !delete.is_empty(),
        "unmark returned success but produced zero writes"
    );
    store_session(&mut merged, &clear);
    let shown = resolve_day_agenda(&merged, "2026-1Q", day).remove(0);
    assert_eq!(shown.mark, Some(SessionMark::Class));
    assert_eq!(shown.room, "mine");
}

/// An old change on a weekly session names the meeting the day's timetable
/// has at that position, not one at the same time whose dates have ended.
#[test]
fn an_old_change_names_the_meeting_that_meets_that_day() {
    let mut w = workspace();
    let date = "2026-04-13";
    let mut earlier = w["courses"][0]["meetings"][0].clone();
    earlier["validTo"] = json!("2026-04-12");
    earlier["room"] = json!("expired");
    w["courses"][0]["meetings"][0]["validFrom"] = json!("2026-04-13");
    w["courses"][0]["meetings"]
        .as_array_mut()
        .unwrap()
        .insert(0, earlier);
    let before = resolve_day_agenda(&w, "2026-1Q", date);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].room, "M-101");
    w["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([
            {"id":"inactive","targetKey":"course-weekly-0-2026-04-13","room":"wrong"},
            {"id":"active","targetKey":"course-weekly-1-2026-04-13","room":"right"}
        ]),
    );
    let converted =
        occurrence::convert_legacy_sessions(&w, &SchoolReads::fixture(&w), &Default::default())
            .unwrap();
    convert(&mut w);
    let shown = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    assert_eq!(
        (converted.retired, shown.room),
        (vec!["active".to_owned()], "right".to_owned())
    );
}

/// A value set again after another device cleared the field is written:
/// device A set a room offline; B set another, marked the class, then
/// cleared its room before learning of A. A's value is still in its own
/// record, hidden by B's later clear, and choosing it again stores it.
#[test]
fn a_value_chosen_again_after_another_records_clear_is_written() {
    use crate::merge::local_edit;
    use occurrence::SessionChange;
    let mut w = workspace();
    let date = "2026-04-13";
    let old = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    let edit = |w: &Value, change| {
        occurrence::session_write(w, &SchoolReads::fixture(w), &old.key, change).unwrap()
    };
    let store = |w: &mut Value, change, device: &str, at: &str| {
        let (writes, deletes) = edit(w, change).writes().unwrap();
        assert!(deletes.is_empty());
        assert_eq!(
            writes.len(),
            1,
            "the user's new selection at {at} should produce one write"
        );
        for (id, mut row) in writes {
            row["id"] = json!(id.unwrap_or_else(|| device.to_owned()));
            let rows = w["sessionRecords"].as_array_mut().unwrap();
            let prev = rows.iter().find(|r| r["id"] == row["id"]).cloned();
            let rev = prev.as_ref().map_or(1, |r| r["rev"].as_u64().unwrap() + 1);
            local_edit::edit("session_records", prev.as_ref(), &mut row, rev, at, device).unwrap();
            rows.retain(|r| r["id"] != row["id"]);
            rows.push(row);
        }
    };
    w["sessionRecords"] = json!([]);
    let mut peer = w.clone();
    store(
        &mut peer,
        SessionChange::Room {
            room: "A".into(),
            seen: None,
        },
        "peer",
        "2026-04-02T09:00:00Z",
    );
    store(
        &mut w,
        SessionChange::Room {
            room: "B".into(),
            seen: None,
        },
        "local",
        "2026-04-02T10:00:00Z",
    );
    store(
        &mut w,
        SessionChange::Mark(SessionMark::Cancelled),
        "local",
        "2026-04-02T11:00:00Z",
    );
    store(
        &mut w,
        SessionChange::Room {
            room: String::new(),
            seen: None,
        },
        "local",
        "2026-04-02T12:00:00Z",
    );
    w["sessionRecords"]
        .as_array_mut()
        .unwrap()
        .push(peer["sessionRecords"][0].clone());
    let current_room = |w: &Value| {
        crate::schedule::class_room::class_room(w, &SchoolReads::fixture(w).rooms, &old.key)
            .unwrap()
            .room
    };
    assert_eq!(current_room(&w), "M-101");
    store(
        &mut w,
        SessionChange::Room {
            room: "A".into(),
            seen: None,
        },
        "local",
        "2026-04-02T13:00:00Z",
    );
    assert_eq!(current_room(&w), "A");
}

/// What waits for the person, and the decision that settles it, as
/// `WorkspaceIntent::DecideSession` stores it.
fn reviews(w: &Value) -> Vec<occurrence::SessionReview> {
    occurrence::session_reviews(w, &SchoolReads::fixture(w)).unwrap()
}
fn decide(
    w: &mut Value,
    review: &occurrence::SessionReview,
    decision: occurrence::SessionDecision,
) {
    let done = occurrence::review_write(
        w,
        &SchoolReads::fixture(w),
        &review.id,
        &review.version,
        decision,
    )
    .unwrap();
    store_session(w, &done);
}

/// A room the school changes while the person's form is open is theirs to
/// decide: the form sends back the room it showed, so the record holds that
/// one as the published room, the block is flagged, and the review shows the
/// room then, theirs and the school's now. Following the school settles it.
#[test]
fn a_room_the_school_changes_while_the_form_is_open_is_the_persons_to_decide() {
    let mut w = workspace();
    let date = "2026-04-13";
    let old = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    let opened =
        crate::schedule::class_room::class_room(&w, &SchoolReads::fixture(&w).rooms, &old.key)
            .unwrap();
    assert_eq!(
        (opened.room.as_str(), opened.seen.as_str()),
        ("M-101", "M-101")
    );
    w["courses"][0]["meetings"][0]["room"] = json!("official after open");
    let done = occurrence::session_write(
        &w,
        &SchoolReads::fixture(&w),
        &old.key,
        occurrence::SessionChange::Room {
            room: "mine".to_owned(),
            seen: Some(opened.seen.clone()),
        },
    )
    .unwrap();
    store_session(&mut w, &done);
    assert_eq!(w["sessionRecords"][0]["room"]["base"], "M-101");
    let now = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    assert_eq!(
        (now.room.as_str(), now.source_changed),
        ("mine", Some(true))
    );
    let waiting = reviews(&w);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].issue, occurrence::SessionIssue::Fields);
    assert_eq!(
        waiting[0].fields,
        [occurrence::FieldReview {
            field: occurrence::SessionField::Room,
            base: Some("M-101".into()),
            mine: Some("mine".into()),
            current: Some("official after open".into()),
        }]
    );
    let follow = occurrence::SessionDecision::Follow {
        field: occurrence::SessionField::Room,
    };
    decide(&mut w, &waiting[0], follow.clone());
    let settled = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    assert_eq!(
        (settled.room.as_str(), settled.source_changed),
        ("official after open", None)
    );
    assert!(reviews(&w).is_empty());
    // A decision on what is no longer shown is refused.
    let stale = occurrence::review_write(
        &w,
        &SchoolReads::fixture(&w),
        &waiting[0].id,
        &waiting[0].version,
        follow,
    );
    assert!(stale.is_err());
}

/// A lesson the school moves to a time that shares none with where the
/// person marked it takes nothing over on its own: the mark waits in the
/// reviews, with the moved lesson suggested, and no unrelated block is
/// flagged. Attaching it there moves the mark with it, once.
#[test]
fn a_mark_whose_lesson_moved_away_waits_until_the_person_attaches_it() {
    let mut w = workspace();
    let date = "2026-04-13";
    let prior = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    mark_session(&mut w, &prior.key, "quiz");
    w["courses"][0]["meetings"][0]["startTime"] = json!("10:45");
    w["courses"][0]["meetings"][0]["endTime"] = json!("12:25");
    let shown = resolve_day_agenda(&w, "2026-1Q", date);
    assert_eq!(shown.len(), 1);
    assert_ne!(shown[0].quiz, Some(true), "must not transfer automatically");
    assert_eq!(shown[0].source_changed, None);
    assert_eq!(w["sessionRecords"].as_array().unwrap().len(), 1);
    let waiting = reviews(&w);
    assert_eq!(waiting.len(), 1);
    let review = &waiting[0];
    assert_eq!(review.issue, occurrence::SessionIssue::Missing);
    assert_eq!(
        (review.changed.start_time.as_str(), review.changed.mark),
        ("08:50", SessionMark::Quiz)
    );
    let suggested = review.suggested.clone().unwrap();
    assert_eq!(suggested.start_time, "10:45");
    decide(
        &mut w,
        review,
        occurrence::SessionDecision::Attach {
            date: suggested.date,
            start_time: suggested.start_time,
            end_time: suggested.end_time,
        },
    );
    let attached = resolve_day_agenda(&w, "2026-1Q", date);
    assert_eq!(attached.len(), 1);
    assert_eq!(
        (attached[0].start_time.as_str(), attached[0].quiz),
        ("10:45", Some(true))
    );
    assert!(reviews(&w).is_empty());
}

fn set_room_as_the_form_does(w: &mut Value, key: &str, room: &str) {
    let school = SchoolReads::fixture(w);
    let opened = crate::schedule::class_room::class_room(w, &school.rooms, key).unwrap();
    let done = occurrence::session_write(
        w,
        &school,
        key,
        occurrence::SessionChange::Room {
            room: room.into(),
            seen: Some(opened.seen),
        },
    )
    .unwrap();
    store_session(w, &done);
}

/// A class moved to another day is found between the lessons either side
/// of it when the person changed it: only the middle Monday moves to
/// Tuesday, and the Mondays before and after stay.
#[test]
fn a_review_finds_a_class_moved_to_another_day_between_its_neighbours() {
    let mut w = workspace();
    let date = "2026-04-20";
    let mut left = w["courses"][0]["meetings"][0].clone();
    let mut right = left.clone();
    let mut moved = left.clone();
    left["validTo"] = json!("2026-04-21");
    right["validFrom"] = json!("2026-04-22");
    right["room"] = json!("M-202");
    w["courses"][0]["meetings"] = json!([left, right]);
    let old = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    mark_session(&mut w, &old.key, "quiz");
    left["validTo"] = json!("2026-04-19");
    moved["days"] = json!([2]);
    moved["validFrom"] = json!("2026-04-21");
    moved["validTo"] = json!("2026-04-21");
    w["courses"][0]["meetings"] = json!([left, moved, right]);
    for day in ["2026-04-13", "2026-04-21", "2026-04-27"] {
        let shown = resolve_day_agenda(&w, "2026-1Q", day);
        assert_eq!(shown.len(), 1, "missing source {day}");
        assert_ne!(shown[0].quiz, Some(true));
    }
    let waiting = reviews(&w);
    assert_eq!(waiting.len(), 1);
    let item = &waiting[0];
    assert_eq!(item.issue, occurrence::SessionIssue::Missing);
    assert_eq!(
        (
            item.before.as_ref().map(|l| l.date.as_str()),
            item.candidates
                .iter()
                .map(|l| l.date.as_str())
                .collect::<Vec<_>>(),
            item.after.as_ref().map(|l| l.date.as_str())
        ),
        (Some("2026-04-13"), vec!["2026-04-21"], Some("2026-04-27"))
    );
}

/// Keeping a change whose class is gone as the person's own lesson never
/// replaces a lesson they already added there: it is refused and both stay.
#[test]
fn keeping_a_change_as_ones_own_never_replaces_a_lesson_added_there() {
    let mut w = workspace();
    let date = "2026-04-20";
    let old = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    mark_session(&mut w, &old.key, "quiz");
    w["courses"][0]["meetings"][0]["days"] = json!([2]);
    let draft = ClassDayDraft {
        add: vec![date.to_owned()],
        remove: vec![],
        marks: vec![],
    };
    let extra =
        occurrence::class_days_write(&w, &SchoolReads::fixture(&w), "course", &draft).unwrap();
    store_session(&mut w, &extra);
    let own = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    assert!(own.key.contains("-extra-"));
    let room = occurrence::session_write(
        &w,
        &SchoolReads::fixture(&w),
        &own.key,
        occurrence::SessionChange::Room {
            room: "Studio 2".into(),
            seen: None,
        },
    )
    .unwrap();
    store_session(&mut w, &room);
    assert_eq!(resolve_day_agenda(&w, "2026-1Q", date)[0].room, "Studio 2");
    let waiting = reviews(&w);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].issue, occurrence::SessionIssue::Missing);
    let result = occurrence::review_write(
        &w,
        &SchoolReads::fixture(&w),
        &waiting[0].id,
        &waiting[0].version,
        occurrence::SessionDecision::Personal,
    );
    if let Ok(done) = &result {
        store_session(&mut w, done);
        let current = resolve_day_agenda(&w, "2026-1Q", date);
        let labels: Vec<_> = current.iter().map(|b| (&b.room, b.mark)).collect();
        assert!(
            current.iter().any(|b| b.room == "Studio 2"),
            "existing room was lost: {labels:?}, {} outstanding reviews",
            reviews(&w).len()
        );
    }
    assert!(
        matches!(result, Err(RuleError::Conflict(_))),
        "a new choice is needed before replacing an existing personal lesson"
    );
}

fn room_attached_after_the_school_moved_its_class() -> Value {
    let mut w = workspace();
    let date = "2026-04-20";
    let old = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    set_room_as_the_form_does(&mut w, &old.key, "Studio 2");
    w["courses"][0]["meetings"][0]["startTime"] = json!("10:45");
    w["courses"][0]["meetings"][0]["endTime"] = json!("12:25");
    let review = reviews(&w).remove(0);
    let to = review.suggested.clone().unwrap();
    decide(
        &mut w,
        &review,
        occurrence::SessionDecision::Attach {
            date: to.date,
            start_time: to.start_time,
            end_time: to.end_time,
        },
    );
    assert!(reviews(&w).is_empty());
    assert_eq!(resolve_day_agenda(&w, "2026-1Q", date)[0].room, "Studio 2");
    w
}

/// The lesson a change was attached to is flagged when the school then
/// changes a field the person set.
#[test]
fn the_lesson_a_change_was_attached_to_is_flagged_when_the_school_changes_it() {
    let mut w = room_attached_after_the_school_moved_its_class();
    w["courses"][0]["meetings"][0]["room"] = json!("Changed by school");
    let waiting = reviews(&w);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].issue, occurrence::SessionIssue::Fields);
    let shown = resolve_day_agenda(&w, "2026-1Q", "2026-04-20").remove(0);
    assert_eq!(shown.room, "Studio 2");
    assert_eq!(
        shown.source_changed,
        Some(true),
        "the attached 10:45 lesson should flag its room conflict"
    );
}

/// A lesson the person chose for a change stays theirs when the school
/// publishes another lesson where the change was first made: no review
/// comes back, and the new lesson shows as published.
#[test]
fn a_confirmed_attachment_holds_when_the_school_adds_a_lesson_where_it_was() {
    let mut w = room_attached_after_the_school_moved_its_class();
    let added = workspace()["courses"][0]["meetings"][0].clone();
    w["courses"][0]["meetings"]
        .as_array_mut()
        .unwrap()
        .insert(0, added);
    let current = resolve_day_agenda(&w, "2026-1Q", "2026-04-20");
    let shown: Vec<_> = current
        .iter()
        .map(|b| (b.start_time.as_str(), b.room.as_str()))
        .collect();
    let waiting = reviews(&w);
    assert_eq!(
        shown,
        [("08:50", "M-101"), ("10:45", "Studio 2")],
        "review reopened: {:?}",
        waiting
            .iter()
            .map(|r| (r.issue, r.candidates.len()))
            .collect::<Vec<_>>()
    );
    assert!(waiting.is_empty());
}

/// A lesson the person added has no school room, so setting its room from
/// the form raises no conflict.
#[test]
fn a_lesson_the_person_added_has_no_school_room_to_conflict_with() {
    let mut w = workspace();
    let date = "2026-04-14";
    let draft = ClassDayDraft {
        add: vec![date.to_owned()],
        remove: vec![],
        marks: vec![],
    };
    let extra =
        occurrence::class_days_write(&w, &SchoolReads::fixture(&w), "course", &draft).unwrap();
    store_session(&mut w, &extra);
    assert!(reviews(&w).is_empty());
    let own = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    set_room_as_the_form_does(&mut w, &own.key, "Studio 2");
    let shown = resolve_day_agenda(&w, "2026-1Q", date).remove(0);
    assert_eq!(shown.room, "Studio 2");
    let waiting = reviews(&w);
    assert!(
        waiting.is_empty() && shown.source_changed.is_none(),
        "warning {:?}, reviews {:?}",
        shown.source_changed,
        waiting
            .iter()
            .map(|r| (&r.fields, r.issue))
            .collect::<Vec<_>>()
    );
}

/// Two meetings alike but for their dates are both kept: the one that
/// starts later is that day's class, and an old change on it converts.
#[test]
fn meetings_alike_but_for_their_dates_are_both_kept() {
    let mut w = workspace();
    let mut earlier = w["courses"][0]["meetings"][0].clone();
    earlier["validTo"] = json!("2026-04-19");
    w["courses"][0]["meetings"][0]["validFrom"] = json!("2026-04-20");
    w["courses"][0]["meetings"]
        .as_array_mut()
        .unwrap()
        .insert(0, earlier);
    assert_eq!(resolve_day_agenda(&w, "2026-1Q", "2026-04-13").len(), 1);
    let date = "2026-04-20";
    let shown = resolve_day_agenda(&w, "2026-1Q", date);
    assert_eq!(
        shown.len(),
        1,
        "the second meeting is active today even in the same room"
    );
    w["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([
            {"id":"active","targetKey":"course-weekly-1-2026-04-20","room":"Studio 2"}
        ]),
    );
    convert(&mut w);
    assert_eq!(resolve_day_agenda(&w, "2026-1Q", date)[0].room, "Studio 2");
}

/// A review of an exam moved onto a class that takes place shows the exam
/// as the person entered it: its date, times and room.
#[test]
fn a_review_of_a_moved_exam_shows_the_exam_as_entered() {
    let mut w = workspace();
    let from = "2026-04-13";
    let to = "2026-04-20";
    let old = resolve_day_agenda(&w, "2026-1Q", from).remove(0);
    mark_session(&mut w, &old.key, "exam");
    let correction = exams::ExamCorrection {
        date: Some(to.into()),
        room: Some("Exam hall".into()),
        start_time: Some("09:00".into()),
        end_time: Some("10:00".into()),
    };
    let done = occurrence::session_write(
        &w,
        &SchoolReads::fixture(&w),
        &old.key,
        occurrence::SessionChange::Exam(correction),
    )
    .unwrap();
    store_session(&mut w, &done);
    let waiting = reviews(&w);
    assert_eq!(waiting.len(), 1);
    let item = &waiting[0];
    assert_eq!(item.issue, occurrence::SessionIssue::Occupied);
    let mine = &item.changed;
    assert_eq!(
        (
            mine.date.as_str(),
            mine.start_time.as_str(),
            mine.end_time.as_str(),
            mine.room.as_deref()
        ),
        (to, "09:00", "10:00", Some("Exam hall")),
        "the decision must show the attempted exam, candidates {:?}",
        item.candidates
    );
    // The suggested lesson is one the change can go to.
    let choose = |dest: &occurrence::ReviewLesson| {
        occurrence::review_write(
            &w,
            &SchoolReads::fixture(&w),
            &item.id,
            &item.version,
            occurrence::SessionDecision::Attach {
                date: dest.date.clone(),
                start_time: dest.start_time.clone(),
                end_time: dest.end_time.clone(),
            },
        )
    };
    assert!(item
        .candidates
        .iter()
        .any(|c| c.date == to && choose(c).is_ok()));
    if let Some(dest) = &item.suggested {
        let action = choose(dest);
        assert!(
            action.is_ok(),
            "suggested {} {} is immediately refused: {:?}",
            dest.date,
            dest.start_time,
            action.err()
        );
    }
}

/// The term's first class has only a neighbour after it: moved a day, it is
/// found between the term's start and that neighbour, and never attached
/// for the person.
#[test]
fn a_first_class_moved_a_day_is_found_from_the_terms_edge() {
    let mut w = workspace();
    let mut first = w["courses"][0]["meetings"][0].clone();
    let mut rest = first.clone();
    first["validTo"] = json!("2026-04-19");
    rest["validFrom"] = json!("2026-04-20");
    w["courses"][0]["meetings"] = json!([first, rest]);
    let key = resolve_day_agenda(&w, "2026-1Q", "2026-04-13")
        .remove(0)
        .key;
    mark_session(&mut w, &key, "quiz");
    w["courses"][0]["meetings"][0]["days"] = json!([2]);
    w["courses"][0]["meetings"][0]["validFrom"] = json!("2026-04-14");
    let actual = resolve_day_agenda(&w, "2026-1Q", "2026-04-14");
    assert_eq!(actual.len(), 1);
    assert_ne!(actual[0].quiz, Some(true));
    let waiting = reviews(&w);
    assert_eq!(waiting.len(), 1);
    assert!(
        waiting[0].candidates.iter().any(|l| l.date == "2026-04-14"),
        "new date not selectable: candidates {:?}, after {:?}",
        waiting[0].candidates,
        waiting[0].after
    );
}

/// Two classes the person changed become one the school publishes over both:
/// each change is ambiguous, and one can still be attached elsewhere rather
/// than only discarded.
#[test]
fn a_change_of_two_classes_merged_into_one_can_be_attached_elsewhere() {
    let mut w = workspace();
    let mut second = w["courses"][0]["meetings"][0].clone();
    second["startTime"] = json!("10:45");
    second["endTime"] = json!("12:25");
    w["courses"][0]["meetings"]
        .as_array_mut()
        .unwrap()
        .push(second);
    let day = "2026-04-20";
    let old = resolve_day_agenda(&w, "2026-1Q", day);
    assert_eq!(old.len(), 2);
    mark_session(&mut w, &old[0].key, "quiz");
    set_room_as_the_form_does(&mut w, &old[1].key, "Studio 2");
    w["courses"][0]["meetings"][0]["endTime"] = json!("12:25");
    w["courses"][0]["meetings"][1]["startTime"] = json!("13:00");
    w["courses"][0]["meetings"][1]["endTime"] = json!("14:40");
    let waiting = reviews(&w);
    assert_eq!(waiting.len(), 2);
    assert!(waiting
        .iter()
        .all(|r| r.issue == occurrence::SessionIssue::Ambiguous));
    // What a review offers, its suggestion included, its decision accepts:
    // the class both changes name is no lesson either can be attached to.
    for change in &waiting {
        for c in &change.candidates {
            let attach = occurrence::SessionDecision::Attach {
                date: c.date.clone(),
                start_time: c.start_time.clone(),
                end_time: c.end_time.clone(),
            };
            let decided = occurrence::review_write(
                &w,
                &SchoolReads::fixture(&w),
                &change.id,
                &change.version,
                attach,
            );
            assert!(
                decided.is_ok(),
                "{} {} is offered, then refused",
                c.date,
                c.start_time
            );
        }
        let offered = |s: &occurrence::ReviewLesson| change.candidates.contains(s);
        assert!(change.suggested.as_ref().is_none_or(offered));
    }
    let item = waiting
        .iter()
        .find(|r| r.changed.room.as_deref() == Some("Studio 2"))
        .unwrap();
    let try_action = |choice| {
        occurrence::review_write(
            &w,
            &SchoolReads::fixture(&w),
            &item.id,
            &item.version,
            choice,
        )
    };
    assert!(try_action(occurrence::SessionDecision::Discard).is_ok());
    assert!(
        try_action(occurrence::SessionDecision::Personal).is_ok()
            || item
                .candidates
                .iter()
                .any(|c| try_action(occurrence::SessionDecision::Attach {
                    date: c.date.clone(),
                    start_time: c.start_time.clone(),
                    end_time: c.end_time.clone()
                })
                .is_ok()),
        "ambiguous room change can only be discarded: fields {:?}, candidates {:?}",
        item.fields,
        item.candidates
    );
}

/// An old change of a class the school no longer holds that day names that
/// lesson, gone: converted, it waits for the person rather than staying in
/// the old format. One of a date the person added and took out since is
/// theirs to drop, and goes.
#[test]
fn a_converted_change_of_a_class_gone_since_waits_for_the_person() {
    let mut w = workspace();
    w["courses"][0]["meetings"][0]["validTo"] = json!("2026-04-19");
    // The person added the 21st and took it out again.
    w["courses"][0]["overrides"] = json!({"extraClasses": [], "history": {
        "rev": 1, "fields": {"extraClasses/2026-04-21": [1_775_520_000_000_i64, 0, "test"]}
    }});
    w["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([
            {"id":"gone","targetKey":"course-weekly-0-2026-04-20","mark":"quiz"},
            {"id":"dropped","targetKey":"course-extra-2026-04-21","mark":"quiz"}
        ]),
    );
    convert(&mut w);
    assert!(w["scheduleOverrides"].as_array().unwrap().is_empty());
    assert!(resolve_day_agenda(&w, "2026-1Q", "2026-04-20").is_empty());
    let waiting = reviews(&w);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].issue, occurrence::SessionIssue::Missing);
    assert_eq!(waiting[0].changed.mark, SessionMark::Quiz);
}

/// A class the school took away before the conversion (the 20th, between
/// the 13th and the 27th), which the person had changed in the old format.
/// Its room change waits with no other week offered; its removal, which the
/// school made too, waits for nothing.
#[test]
fn a_change_of_a_class_gone_before_converting_finds_its_neighbours() {
    let waiting = |change: Value| {
        let mut w = workspace();
        let original = w["courses"][0]["meetings"][0].clone();
        let mut first = original.clone();
        let mut rest = original;
        first["validTo"] = json!("2026-04-19");
        rest["validFrom"] = json!("2026-04-27");
        w["courses"][0]["meetings"] = json!([first, rest]);
        let mut row = json!({"id":"old","targetKey":"course-weekly-0-2026-04-20"});
        row.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        w["scheduleOverrides"] = stored_rows("scheduleOverrides", json!([row]));
        convert(&mut w);
        assert!(w["scheduleOverrides"].as_array().unwrap().is_empty());
        reviews(&w)
    };
    let room = waiting(json!({"room":"Studio 2"}));
    assert_eq!(room.len(), 1);
    assert_eq!(room[0].issue, occurrence::SessionIssue::Missing);
    assert!(room[0].candidates.is_empty(), "{:?}", room[0].candidates);
    assert!(waiting(json!({"hidden":true})).is_empty());
}

/// A class the person removed in the old format, the only change on its
/// day, has its neighbours in the term once converted. The school removing
/// that class too, and nothing else, leaves nothing for the person to
/// decide.
#[test]
fn a_converted_removal_the_school_also_made_waits_for_nothing() {
    let mut w = workspace();
    let original = w["courses"][0]["meetings"][0].clone();
    let date = "2026-04-20";
    let mut first = original.clone();
    let mut rest = original.clone();
    first["validTo"] = json!("2026-04-19");
    rest["validFrom"] = json!("2026-04-27");
    w["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([
            {"id":"hidden","targetKey":"course-weekly-0-2026-04-20","hidden":true}
        ]),
    );
    convert(&mut w);
    assert!(w["scheduleOverrides"].as_array().unwrap().is_empty());
    assert!(resolve_day_agenda(&w, "2026-1Q", date).is_empty());
    assert!(reviews(&w).is_empty());
    w["courses"][0]["meetings"] = json!([first, rest]);
    assert_eq!(resolve_day_agenda(&w, "2026-1Q", "2026-04-13").len(), 1);
    assert_eq!(resolve_day_agenda(&w, "2026-1Q", "2026-04-27").len(), 1);
    assert!(reviews(&w).is_empty());
}

/// A change converted from the old format and the same change made now find
/// the same lessons to go to once their class is gone: both know the
/// lessons either side of it in the term.
#[test]
fn a_converted_change_finds_the_candidates_a_new_one_does() {
    let mut current = workspace();
    let mut previous = current.clone();
    let date = "2026-04-20";
    let key = resolve_day_agenda(&current, "2026-1Q", date).remove(0).key;
    set_room_as_the_form_does(&mut current, &key, "Studio 2");
    previous["scheduleOverrides"] = stored_rows(
        "scheduleOverrides",
        json!([
            {"id":"mine","targetKey":"course-weekly-0-2026-04-20","room":"Studio 2"}
        ]),
    );
    convert(&mut previous);
    let mut first = current["courses"][0]["meetings"][0].clone();
    let mut moved = first.clone();
    let mut rest = first.clone();
    first["validTo"] = json!("2026-04-19");
    moved["validFrom"] = json!("2026-04-21");
    moved["validTo"] = json!("2026-04-21");
    moved["days"] = json!([2]);
    rest["validFrom"] = json!("2026-04-27");
    let meetings = json!([first, moved, rest]);
    let candidates = |mut w: Value| {
        assert_eq!(resolve_day_agenda(&w, "2026-1Q", date)[0].room, "Studio 2");
        w["courses"][0]["meetings"] = meetings.clone();
        let mut waiting = reviews(&w);
        assert_eq!(waiting.len(), 1);
        let dates = waiting.remove(0).candidates.into_iter().map(|c| c.date);
        dates.collect::<Vec<_>>()
    };
    let normal = candidates(current);
    assert_eq!(normal, vec!["2026-04-21"]);
    assert_eq!(candidates(previous), normal);
}

/// The published layer joins a course's weekly meetings and its intensive
/// days. A weekly meeting and an intensive day stating one slot's room
/// differently show one lesson, flagged as changed by its sources.
#[test]
fn a_weekly_meeting_and_an_intensive_day_disagreeing_show_one_flagged_lesson() {
    let mut w = workspace();
    let date = "2026-04-13";
    w["intensiveSchedules"] = stored_rows(
        "intensiveSchedules",
        json!([
            {"id":"intensive","courseId":"course","from":date,"to":date,"room":"Studio 2","periods":[1,2],"days":[{"date":date,"periods":[1,2]}]}
        ]),
    );
    let day = resolve_day_agenda(&w, "2026-1Q", date);
    assert_eq!(day.len(), 1);
    assert_eq!(day[0].source_changed, Some(true));
}
