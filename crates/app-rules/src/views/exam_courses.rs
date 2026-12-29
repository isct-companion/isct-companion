//! The courses 過去問 › 探す lists: this quarter's enrolled courses, read
//! from the device, each marked with whether it has an exam this quarter. Each opens its subject on ScienceTokyoExam only when
//! tapped, so listing them asks the site nothing.
use crate::error::RuleError;
use crate::schedule::course_scope::enrolments;
use crate::schedule::exams::{exam_views, quizzes_count};
use crate::schedule::school_reads::SchoolReads;
use crate::views::search::subject_codes;
use crate::workspace::contracts::Course;
use crate::workspace::dates::Term;
use crate::workspace::records::text;
use crate::workspace::rows;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamCourseList {
    pub courses: Vec<ExamCourse>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamCourse {
    pub course_id: String,
    pub title: String,
    pub instructor: String,
    /// The codes its subject is looked up by; empty when it has none, and
    /// then it cannot be opened.
    pub subject_codes: Vec<String>,
    /// The quarter's exams this app keeps (the exam timetable with the
    /// person's corrections and marked sessions) include one for this
    /// course. A course without one is listed after the rest, folded away.
    pub has_exam: bool,
}

/// Courses with a live membership in the current quarter that was not
/// withdrawn. Plan items are only planned, not taken, so they are left out.
pub(crate) fn current(
    workspace: &Value,
    school: &SchoolReads,
) -> Result<ExamCourseList, RuleError> {
    let term = text(workspace, "currentTerm")
        .ok_or_else(|| RuleError::InvalidInput("Current term is unavailable.".into()))?;
    let term = Term::parse(term)?.to_string();
    let taken: HashSet<String> = enrolments(workspace)
        .filter(|row| row.term_id == term)
        .map(|row| row.course_id)
        .collect();
    let quizzes = quizzes_count(workspace);
    let examined: HashSet<String> = exam_views(workspace, school, &term)?
        .into_iter()
        .filter(|exam| {
            (exam.kind == "exam" || (quizzes && exam.kind == "quiz")) && exam.status == "scheduled"
        })
        .filter_map(|exam| exam.course_id)
        .collect();
    let courses = rows::all::<Course>(workspace)
        .filter(|course| taken.contains(&course.meta.id))
        .map(|course| ExamCourse {
            subject_codes: subject_codes(workspace, school, &course),
            has_exam: examined.contains(&course.meta.id),
            course_id: course.meta.id,
            title: course.title,
            instructor: course.instructor,
        })
        .collect();
    Ok(ExamCourseList { courses })
}
