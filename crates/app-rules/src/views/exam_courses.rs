//! The courses 過去問 › 探す lists: this quarter's enrolled courses, read
//! from the device, each marked with whether it has an exam this quarter. Each opens its subject on ScienceTokyoExam only when
//! tapped, so listing them asks the site nothing.
use crate::error::RuleError;
use crate::schedule::exams::{exam_views, quizzes_count};
use crate::schedule::school_reads::SchoolReads;
use crate::text::locale;
use crate::text::locale::ContentLanguage;
use crate::views::search::subject_codes;
use crate::workspace::dates::Term;
use crate::workspace::records::{array, enrolled, text, visible};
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
    let taken: HashSet<&str> = array(workspace, "memberships")
        .iter()
        .filter(|row| enrolled(row) && text(row, "termId") == Some(term.as_str()))
        .filter_map(|row| text(row, "courseId"))
        .collect();
    let quizzes = quizzes_count(workspace);
    let examined: HashSet<String> = exam_views(workspace, school, &term)
        .into_iter()
        .filter(|exam| {
            (exam.kind == "exam" || (quizzes && exam.kind == "quiz")) && exam.status == "scheduled"
        })
        .filter_map(|exam| exam.course_id)
        .collect();
    let language = ContentLanguage::of(workspace);
    let courses = array(workspace, "courses")
        .iter()
        .filter(|course| visible(course))
        .filter_map(|course| Some((text(course, "id")?, course)))
        .filter(|(id, _)| taken.contains(id))
        .map(|(id, course)| ExamCourse {
            course_id: id.into(),
            title: course_label(course, "title", "/overrides/title", language),
            instructor: course_label(course, "instructor", "/overrides/instructor", language),
            subject_codes: subject_codes(workspace, school, course),
            has_exam: examined.contains(id),
        })
        .collect();
    Ok(ExamCourseList { courses })
}

fn course_label(
    course: &Value,
    field: &str,
    override_path: &str,
    language: ContentLanguage,
) -> String {
    course
        .pointer(override_path)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            locale::pick(
                course.get("names").and_then(|names| names.get(field)),
                language,
            )
            .or_else(|| text(course, field))
            .unwrap_or_default()
            .to_owned()
        })
}
