//! One row of the exam timetable as a view, before the person's corrections:
//! finding the row, its clock times, and the course it belongs to.
use super::view::{ExamSchedule, ExamView};
use crate::rooms::Rooms;
use crate::schedule::course_scope::term_courses;
use crate::schedule::school_reads::SchoolReads;
use crate::school::syllabus::course_code_key;
use crate::text::locale::pick;
use crate::workspace::contracts::{Course, Membership, SourceProvider};
use crate::workspace::periods::{canonical_clock, clock_for_periods, TeachingPeriod};
use crate::workspace::records::text;
use crate::workspace::rows;
use serde_json::Value;
use std::collections::HashSet;

pub(super) fn published_row<'a>(school: &'a SchoolReads, key: &str) -> Option<(&'a Value, String)> {
    school
        .exams
        .rows()
        .iter()
        .filter(|exam| exam_key(exam) == key)
        .find_map(|exam| Some((exam, exam_term(exam)?)))
}

pub(super) fn source_view_with(
    rooms: &Rooms,
    exam: &Value,
    term: &str,
    teaching: &[TeachingPeriod],
    courses: &TermCourses,
) -> ExamView {
    let language = rooms.language();
    let id = text(exam, "id").unwrap_or_default();
    // A feed-resolved offering names the course; otherwise match by code.
    let course = match text(exam, "courseId") {
        Some(id) => courses.find(id),
        None => courses.matched(exam),
    };
    let periods = period_pair(exam).and_then(|pair| period_range(pair, teaching));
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
        course_id: course.map(|course| course.meta.id.clone()),
        auto_linked: course.is_some(),
        code: course_code_key(text(exam, "courseCode").unwrap_or_default()),
        title: pick(exam.get("label"), language)
            .or_else(|| course.map(|course| course.title.as_str()))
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
        color: course_color(course),
        status: text(exam, "status").unwrap_or("scheduled").into(),
        source,
        edited: false,
        mark: None,
        conflict: None,
    }
}

/// An exam's colour: its course's, or that of an exam without one.
pub(super) fn course_color(course: Option<&Course>) -> String {
    course.map_or_else(|| "#c98245".into(), |course| course.color.clone())
}

/// The courses an exam of one term can belong to.
pub(super) struct TermCourses {
    pub(super) courses: Vec<Course>,
    /// Each course's code as exam matching compares it, in their order.
    codes: Vec<String>,
    /// The courses a school record, not the person, says they take this term.
    enrolled: HashSet<String>,
}

impl TermCourses {
    pub(super) fn new(workspace: &Value, term: &str) -> Self {
        let courses = term_courses(workspace, term);
        Self {
            codes: courses
                .iter()
                .map(|course| course_code_key(&course.code))
                .collect(),
            courses,
            enrolled: rows::all::<Membership>(workspace)
                .filter(|row| {
                    row.enrolled()
                        && row.term_id == term
                        && row.evidence.provider != SourceProvider::Manual
                })
                .map(|row| row.course_id)
                .collect(),
        }
    }

    pub(super) fn find(&self, id: &str) -> Option<&Course> {
        self.courses.iter().find(|course| course.meta.id == id)
    }

    /// A class suffix is part of the identity. Never guess a neighbouring class or
    /// a different academic year's course from the base code.
    /// Code is a lookup key inside one term, and only the canonical full code
    /// counts: a historical LMS alias cannot silently bind an exam.
    fn matched(&self, exam: &Value) -> Option<&Course> {
        let code = course_code_key(text(exam, "courseCode").unwrap_or_default());
        let offering = text(exam, "syllabusCourseId");
        let mut candidates = self
            .courses
            .iter()
            .zip(&self.codes)
            .filter(|(course, course_code)| {
                (if let Some(offering) = offering {
                    course.offering_id.as_deref() == Some(offering)
                } else {
                    !code.is_empty() && **course_code == code
                }) && self.enrolled.contains(&course.meta.id)
            })
            .map(|(course, _)| course);
        candidates.next().filter(|_| candidates.next().is_none())
    }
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

/// The pair a timetable gives, when the teaching table has it.
pub(super) fn period_range(
    (first, last): (u8, u8),
    teaching: &[TeachingPeriod],
) -> Option<[u8; 2]> {
    clock_for_periods(teaching, [first, last]).ok()?;
    Some([first, last])
}

fn period_pair(row: &Value) -> Option<(u8, u8)> {
    let values = row.get("periods")?.as_array()?;
    if values.len() != 2 {
        return None;
    }
    Some((
        u8::try_from(values[0].as_u64()?).ok()?,
        u8::try_from(values[1].as_u64()?).ok()?,
    ))
}

pub(super) fn clock(teaching: &[TeachingPeriod], range: [u8; 2]) -> Option<(String, String)> {
    clock_for_periods(teaching, range)
        .ok()
        .map(|(start, end)| (start.to_owned(), end.to_owned()))
}
