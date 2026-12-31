//! One row of the exam timetable as a view, before the person's corrections:
//! finding the row, its clock times, and the course it belongs to.
use super::view::{ExamSchedule, ExamView};
use crate::rooms::Rooms;
use crate::schedule::course_scope::{enrolments, term_courses};
use crate::schedule::school_reads::SchoolReads;
use crate::school::syllabus::course_code_key;
use crate::workspace::contracts::{Course, Exam, Workspace};
use crate::workspace::periods::{canonical_clock, clock_for_periods, TeachingPeriod};
use std::collections::HashSet;

pub(super) fn published_row<'a>(school: &'a SchoolReads, key: &str) -> Option<(&'a Exam, String)> {
    school
        .exams
        .rows()
        .iter()
        .find(|exam| exam.key() == key)
        .map(|exam| (exam, exam.term()))
}

pub(super) fn source_view_with(
    rooms: &Rooms,
    exam: &Exam,
    term: &str,
    teaching: &[TeachingPeriod],
    courses: &TermCourses,
) -> ExamView {
    let language = rooms.language();
    let room = exam.room.as_ref().and_then(|room| room.pick(language));
    let notes = exam.notes.as_ref().and_then(|notes| notes.pick(language));
    let course = courses.matched(exam);
    let periods = exam.periods.and_then(|pair| period_range(pair, teaching));
    let (start_time, end_time) = match periods.and_then(|range| clock(teaching, range)) {
        Some((start, end)) => (Some(start), Some(end)),
        None => (
            exam.start_time.as_deref().and_then(canonical_clock),
            exam.end_time.as_deref().and_then(canonical_clock),
        ),
    };
    let source = ExamSchedule {
        date: exam.date.clone(),
        start_time,
        end_time,
        room: room.unwrap_or_default().into(),
    };
    let room = rooms.printed(&source.room);
    ExamView {
        id: exam.meta.id.clone(),
        key: exam.key().into(),
        kind: exam.row_kind().into(),
        origin: "published".into(),
        term: term.into(),
        course_id: course.map(|course| course.meta.id.clone()),
        auto_linked: course.is_some(),
        code: course_code_key(&exam.course_code),
        title: exam
            .label
            .pick(language)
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
        notes: notes.map(str::to_owned),
        color: course_color(course),
        status: exam.status.clone(),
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
pub(super) struct TermCourses<'a> {
    pub(super) courses: Vec<&'a Course>,
    /// Each course's code as exam matching compares it, in their order.
    codes: Vec<String>,
    /// The courses a school record, not the person, says they take this term.
    enrolled: HashSet<&'a str>,
}

impl<'a> TermCourses<'a> {
    pub(super) fn new(workspace: &'a Workspace, term: &str) -> Self {
        let courses = term_courses(workspace, term);
        Self {
            codes: courses
                .iter()
                .map(|course| course_code_key(&course.code))
                .collect(),
            courses,
            enrolled: enrolments(workspace)
                .filter(|row| row.term_id == term && !row.is_manual())
                .map(|row| row.course_id.as_str())
                .collect(),
        }
    }

    pub(super) fn find(&self, id: &str) -> Option<&'a Course> {
        self.courses
            .iter()
            .copied()
            .find(|course| course.meta.id == id)
    }

    /// The course the timetable's row is for, when a school record says the
    /// person takes it; one they only try out or left is linked by hand. The
    /// feed names the course, its offering or its code, the surest first.
    ///
    /// A class suffix is part of the identity. Never guess a neighbouring class or
    /// a different academic year's course from the base code.
    /// Code is a lookup key inside one term, and only the canonical full code
    /// counts: a historical LMS alias cannot silently bind an exam.
    fn matched(&self, exam: &Exam) -> Option<&'a Course> {
        let code = course_code_key(&exam.course_code);
        let offering = exam.syllabus_course_id.as_deref();
        let mut candidates = self
            .courses
            .iter()
            .zip(&self.codes)
            .filter(|(course, course_code)| {
                (if let Some(id) = &exam.course_id {
                    course.meta.id == *id
                } else if let Some(offering) = offering {
                    course.offering_id.as_deref() == Some(offering)
                } else {
                    !code.is_empty() && **course_code == code
                }) && self.enrolled.contains(course.meta.id.as_str())
            })
            .map(|(course, _)| *course);
        candidates.next().filter(|_| candidates.next().is_none())
    }
}

impl Exam {
    /// What the timetable names the row by, which corrections go by too.
    pub(crate) fn key(&self) -> &str {
        self.source_key.as_deref().unwrap_or(&self.meta.id)
    }

    /// Its quarter, like `2026-1Q`.
    pub(crate) fn term(&self) -> String {
        format!("{}-{}", self.academic_year, self.quarter.as_str())
    }

    /// A class the timetable lists in the exam period is a `class`; every
    /// other row is an `exam`.
    pub(super) fn row_kind(&self) -> &'static str {
        match self.kind.as_deref() {
            Some("class") => "class",
            _ => "exam",
        }
    }
}

/// The pair a timetable gives, when the teaching table has it.
pub(super) fn period_range(
    (first, last): (u8, u8),
    teaching: &[TeachingPeriod],
) -> Option<[u8; 2]> {
    clock_for_periods(teaching, [first, last]).ok()?;
    Some([first, last])
}

pub(super) fn clock(teaching: &[TeachingPeriod], range: [u8; 2]) -> Option<(String, String)> {
    clock_for_periods(teaching, range)
        .ok()
        .map(|(start, end)| (start.to_owned(), end.to_owned()))
}
