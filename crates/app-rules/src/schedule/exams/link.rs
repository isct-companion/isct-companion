//! The course a published exam belongs to: the choices and clashes the link
//! form shows, and the stored row a choice becomes.
use super::list::{exam_terms, exam_views};
use super::stored_row::{finish_override, override_base, published_source};
use super::view::ExamView;
use crate::error::RuleError;
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::dates::Term;
use crate::workspace::records::text;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamAssociation {
    pub courses: Vec<ExamLinkCourse>,
    /// Other exams (not exam-week classes) already linked to the course.
    pub conflicts: Vec<ExamView>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamLinkCourse {
    pub id: String,
    pub title: String,
    pub code: String,
}

pub fn exam_association(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    course_id: Option<&str>,
) -> Result<ExamAssociation, RuleError> {
    let (source, courses) = published_source(workspace, school, key)?;
    let conflicts = match course_id {
        Some(course_id) => {
            require_link_course(&courses, course_id)?;
            // The course is one of the exam's year; other years are not walked.
            let year = Term::parse(&source.term)?.year;
            let mut terms = exam_terms(workspace, school);
            terms.retain(|term| Term::parse(term).is_ok_and(|term| term.year == year));
            terms
                .iter()
                .flat_map(|term| exam_views(workspace, school, term))
                .filter(|other| {
                    other.key != key
                        && other.kind == "exam"
                        && other.course_id.as_deref() == Some(course_id)
                })
                .collect()
        }
        None => Vec::new(),
    };
    let courses = courses
        .into_iter()
        .filter_map(|course| {
            Some(ExamLinkCourse {
                id: text(course, "id")?.into(),
                title: text(course, "title").unwrap_or_default().into(),
                code: text(course, "code").unwrap_or_default().into(),
            })
        })
        .collect();
    Ok(ExamAssociation { courses, conflicts })
}

/// The stored correction after linking the exam to `course_id`, or to no
/// course. Choosing the course code matching would pick returns to automatic
/// matching.
pub fn linked_exam_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    course_id: Option<&str>,
) -> Result<Option<Value>, RuleError> {
    let (source, courses) = published_source(workspace, school, key)?;
    if let Some(course_id) = course_id {
        require_link_course(&courses, course_id)?;
    }
    linked_source_override(workspace, school, &source, course_id)
}

pub(super) fn linked_source_override(
    workspace: &Value,
    school: &SchoolReads,
    source: &ExamView,
    course_id: Option<&str>,
) -> Result<Option<Value>, RuleError> {
    let mut row = override_base(workspace, school, source);
    row.remove("courseId");
    if course_id != source.course_id.as_deref() {
        row.insert("courseId".into(), course_id.unwrap_or_default().into());
    }
    finish_override(row)
}

fn require_link_course(courses: &[&Value], course_id: &str) -> Result<(), RuleError> {
    if courses
        .iter()
        .any(|course| text(course, "id") == Some(course_id))
    {
        Ok(())
    } else {
        Err(RuleError::InvalidInput(
            "Choose a course from the exam's quarter.".into(),
        ))
    }
}
