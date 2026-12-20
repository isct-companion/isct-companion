//! One row of the exam timetable as a view, before the person's corrections:
//! finding the row, its clock times, and the course it belongs to.
use super::view::{ExamSchedule, ExamView};
use crate::rooms::Rooms;
use crate::schedule::school_reads::SchoolReads;
use crate::school::syllabus::course_code_key;
use crate::text::locale::pick;
use crate::workspace::colors::display_color;
use crate::workspace::periods::{canonical_clock, clock_for_periods, TeachingPeriod};
use crate::workspace::records::{array, enrolled, text};
use serde_json::Value;

pub(super) fn published_row<'a>(school: &'a SchoolReads, key: &str) -> Option<(&'a Value, String)> {
    school
        .exams
        .rows()
        .iter()
        .filter(|exam| exam_key(exam) == key)
        .find_map(|exam| Some((exam, exam_term(exam)?)))
}

pub(super) fn source_view_with(
    workspace: &Value,
    rooms: &Rooms,
    exam: &Value,
    term: &str,
    teaching: &[TeachingPeriod],
    courses: &[&Value],
    codes: &[String],
) -> ExamView {
    let language = rooms.language();
    let id = text(exam, "id").unwrap_or_default();
    // A feed-resolved offering names the course; otherwise match by code.
    let course = match text(exam, "courseId") {
        Some(id) => courses
            .iter()
            .copied()
            .find(|course| text(course, "id") == Some(id)),
        None => matched_course(workspace, courses, codes, term, exam),
    };
    let periods = period_range(exam, teaching);
    let (start_time, end_time) = match periods.and_then(|range| clock(teaching, range)) {
        Some((start, end)) => (Some(start), Some(end)),
        None => (
            text(exam, "startTime").and_then(canonical_clock),
            text(exam, "endTime").and_then(canonical_clock),
        ),
    };
    let source = ExamSchedule {
        date: text(exam, "date").unwrap_or_default().into(),
        start_time,
        end_time,
        room: pick(exam.get("room"), language).unwrap_or_default().into(),
    };
    let room = rooms.printed(&source.room);
    ExamView {
        id: id.into(),
        key: exam_key(exam).into(),
        kind: if text(exam, "kind") == Some("class") {
            "class"
        } else {
            "exam"
        }
        .into(),
        origin: "published".into(),
        term: term.into(),
        course_id: course.and_then(|row| text(row, "id")).map(str::to_owned),
        auto_linked: course.is_some(),
        code: course_code_key(text(exam, "courseCode").unwrap_or_default()),
        title: pick(exam.get("label"), language)
            .or_else(|| course.and_then(|row| text(row, "title")))
            .unwrap_or_default()
            .into(),
        date: source.date.clone(),
        start_time: source.start_time.clone(),
        end_time: source.end_time.clone(),
        periods,
        room: room.raw,
        room_label: room.label,
        room_place: room.place,
        notes: pick(exam.get("notes"), language).map(str::to_owned),
        color: course
            .map(display_color)
            .unwrap_or_else(|| "#c98245".into()),
        status: text(exam, "status").unwrap_or("scheduled").into(),
        source,
        edited: false,
        mark: None,
        conflict: None,
    }
}

/// Each of `courses`' code as exam matching compares it, in their order.
pub(super) fn course_code_keys(courses: &[&Value]) -> Vec<String> {
    courses
        .iter()
        .map(|course| {
            text(course, "code")
                .map(course_code_key)
                .unwrap_or_default()
        })
        .collect()
}

/// A class suffix is part of the identity. Never guess a neighbouring class or
/// a different academic year's course from the base code.
/// `codes` are `courses`' code keys, in their order. Code is a lookup key
/// inside one term, and only the canonical full code counts: a historical
/// LMS alias cannot silently bind an exam.
fn matched_course<'a>(
    workspace: &Value,
    courses: &[&'a Value],
    codes: &[String],
    term: &str,
    exam: &Value,
) -> Option<&'a Value> {
    let code = course_code_key(text(exam, "courseCode").unwrap_or_default());
    let offering = text(exam, "syllabusCourseId");
    let candidates: Vec<_> = courses
        .iter()
        .copied()
        .zip(codes)
        .filter(|(course, course_code)| {
            (if let Some(offering) = offering {
                text(course, "offeringId") == Some(offering)
            } else {
                !code.is_empty() && **course_code == code
            }) && array(workspace, "memberships").iter().any(|row| {
                enrolled(row)
                    && text(row, "termId") == Some(term)
                    && text(row, "courseId") == text(course, "id")
                    && row.pointer("/evidence/provider").and_then(Value::as_str) != Some("manual")
            })
        })
        .map(|(course, _)| course)
        .collect();
    candidates
        .first()
        .filter(|_| candidates.len() == 1)
        .copied()
}

pub(super) fn exam_key(exam: &Value) -> &str {
    text(exam, "sourceKey")
        .or_else(|| text(exam, "id"))
        .unwrap_or_default()
}

pub(crate) fn exam_term(exam: &Value) -> Option<String> {
    Some(format!(
        "{}-{}",
        exam["academicYear"].as_i64()?,
        text(exam, "quarter")?
    ))
}

pub(super) fn period_range(row: &Value, teaching: &[TeachingPeriod]) -> Option<[u8; 2]> {
    let values = row.get("periods")?.as_array()?;
    if values.len() != 2 {
        return None;
    }
    let range = [
        u8::try_from(values[0].as_u64()?).ok()?,
        u8::try_from(values[1].as_u64()?).ok()?,
    ];
    clock_for_periods(teaching, range).ok()?;
    Some(range)
}

pub(super) fn clock(teaching: &[TeachingPeriod], range: [u8; 2]) -> Option<(String, String)> {
    clock_for_periods(teaching, range)
        .ok()
        .map(|(start, end)| (start.to_owned(), end.to_owned()))
}
