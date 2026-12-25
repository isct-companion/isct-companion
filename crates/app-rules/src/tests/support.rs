//! Workspace inputs and observations shared by the rule and service tests.
#![allow(clippy::unwrap_used, clippy::panic)]
use crate::{
    schedule::occurrence::{Occurrence, OccurrenceKind, SessionMark},
    workspace::records::merge_object,
};
use serde_json::{json, Value};

/// Project the actual blocks delivered by each entry point. In particular a
/// cancelled class can be present in the calendar and absent in the agenda.
#[derive(Debug, PartialEq)]
pub struct Day {
    pub lessons: Vec<Lesson>,
    pub waiting: usize,
}

#[derive(Debug, PartialEq)]
pub struct Lesson {
    pub date: String,
    pub end_time: String,
    pub start_time: String,
    pub room: String,
    pub mark: Option<SessionMark>,
    pub kind: OccurrenceKind,
    pub cancelled: Option<bool>,
    pub quiz: Option<bool>,
    pub source_changed: Option<bool>,
    pub overridden: Option<bool>,
}

impl Day {
    pub fn read(blocks: impl IntoIterator<Item = Occurrence>, waiting: usize) -> Self {
        Self {
            lessons: Self::lessons(blocks),
            waiting,
        }
    }

    pub fn lessons(blocks: impl IntoIterator<Item = Occurrence>) -> Vec<Lesson> {
        blocks
            .into_iter()
            .map(|b| Lesson {
                date: b.date,
                end_time: b.end_time,
                start_time: b.start_time,
                room: b.room,
                mark: b.mark,
                kind: b.kind,
                cancelled: b.cancelled,
                quiz: b.quiz,
                source_changed: b.source_changed,
                overridden: b.overridden,
            })
            .collect()
    }
}

/// `row` with every field the contract requires of a course: a row without
/// one cannot be stored, so no view holds it.
pub fn course(row: Value) -> Value {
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

#[cfg(test)]
pub(crate) fn courses(rows: Value) -> Value {
    rows.as_array()
        .unwrap()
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
    rows.as_array()
        .unwrap()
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

pub(crate) fn meetings(rows: Value) -> Value {
    rows.as_array()
        .unwrap()
        .iter()
        .cloned()
        .map(meeting)
        .collect()
}

pub fn workspace() -> Value {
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
#[cfg(test)]
pub(crate) fn timetable_row(id: &str, kind: &str, date: &str, periods: [u8; 2]) -> Value {
    stored(
        "exams",
        json!({"id":id,"kind":kind,"sourceKey":format!("reference:{id}"),"academicYear":2026,"quarter":"1Q","courseCode":"CSC.T241","date":date,"periods":periods,"room":{"ja":"W8E-E207"},"label":{"ja":"授業"},"status":"scheduled"}),
    )
}

#[cfg(test)]
pub(crate) fn set_rows(data: &mut Value, field: &str, rows: Value) {
    data[field] = stored_rows(field, rows);
}

#[cfg(test)]
pub(crate) fn add_row(data: &mut Value, field: &str, row: Value) {
    data[field].as_array_mut().unwrap().push(stored(field, row));
}

#[cfg(test)]
pub(crate) fn set_meetings(data: &mut Value, rows: Value) {
    data["courses"][0]["meetings"] = meetings(rows);
}

#[cfg(test)]
pub(crate) fn quarter(year: i32, q: &str, start: &str, end: &str) -> [Value; 2] {
    [("quarter-start", start), ("quarter-end", end)].map(|(kind, date)| {
        json!({
            "id":format!("calendar:{year}:{kind}:{q}"), "academicYear":year,
            "quarter":q, "date":date, "type":kind
        })
    })
}
