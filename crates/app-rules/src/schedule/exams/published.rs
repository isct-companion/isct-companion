//! One row of the exam timetable as a view, before the person's corrections:
//! finding the row, its clock times, and the course it belongs to.
use super::view::{ExamSchedule, ExamView};
use crate::rooms::Rooms;
use crate::schedule::course_scope::{enrolments, term_courses};
use crate::schedule::school_reads::SchoolReads;
use crate::school::syllabus::course_code_key;
use crate::workspace::contracts::{Course, Exam, Workspace};
use crate::workspace::periods::{
    canonical_clock, clock_for_periods, teaching_periods, TeachingPeriod,
};
use std::collections::HashSet;

pub(super) fn published_row<'a>(school: &'a SchoolReads, key: &str) -> Option<(&'a Exam, String)> {
    school
        .exams
        .rows()
        .iter()
        .find(|exam| exam.key() == key)
        .map(|exam| (exam, exam.term()))
}

/// What the exams of one term are read with: its rooms, its courses and the
/// clock of its periods.
pub(super) struct TermExams<'a, 'r> {
    pub(super) term: &'r str,
    pub(super) rooms: &'r Rooms,
    pub(super) teaching: Vec<TeachingPeriod>,
    pub(super) courses: TermCourses<'a>,
}

impl<'a, 'r> TermExams<'a, 'r> {
    pub(super) fn new(workspace: &'a Workspace, rooms: &'r Rooms, term: &'r str) -> Self {
        Self {
            term,
            rooms,
            teaching: teaching_periods(workspace).unwrap_or_default(),
            courses: TermCourses::new(workspace, term),
        }
    }

    /// `exam` as the school publishes it.
    pub(super) fn published(&self, exam: &Exam) -> ExamView {
        let language = self.rooms.language();
        let room = exam.room.as_ref().and_then(|room| room.pick(language));
        let notes = exam.notes.as_ref().and_then(|notes| notes.pick(language));
        let course = self.courses.matched(exam);
        let course_title = || course.map(|course| course.title.as_str());
        let title = exam.label.pick(language).or_else(course_title);
        let own_time = |time: &Option<String>| time.as_deref().and_then(canonical_clock);
        let clock = exam.periods.and_then(|pair| self.clock(pair));
        let (periods, start_time, end_time) = match clock {
            Some(clock) => (clock.periods, Some(clock.start), Some(clock.end)),
            None => (None, own_time(&exam.start_time), own_time(&exam.end_time)),
        };
        let source = ExamSchedule {
            date: exam.date.clone(),
            start_time,
            end_time,
            room: room.unwrap_or_default().into(),
        };
        let room = self.rooms.printed(&source.room);
        ExamView {
            id: exam.meta.id.clone(),
            key: exam.key().into(),
            kind: exam.row_kind().into(),
            origin: "published".into(),
            term: self.term.into(),
            course_id: course.map(|course| course.meta.id.clone()),
            auto_linked: course.is_some(),
            code: course_code_key(&exam.course_code),
            title: title.unwrap_or_default().into(),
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

    /// The clock of the periods a record gives, when the teaching table has
    /// them.
    pub(super) fn clock(&self, (first, last): (u8, u8)) -> Option<ExamClock> {
        let periods = [first, last];
        let (start, end) = clock_for_periods(&self.teaching, periods).ok()?;
        Some(ExamClock {
            periods: Some(periods),
            start: start.to_owned(),
            end: end.to_owned(),
        })
    }
}

/// When an exam starts and ends, and the periods that say so.
pub(super) struct ExamClock {
    pub(super) periods: Option<[u8; 2]>,
    pub(super) start: String,
    pub(super) end: String,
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
