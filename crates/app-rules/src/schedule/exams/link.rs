//! The course a published exam belongs to: the choices and clashes the link
//! form shows, and the stored row a choice becomes.
use super::list::{exam_terms, exam_views};
use super::published::TermCourses;
use super::stored_row::{override_base, published_source};
use super::view::ExamView;
use crate::error::RuleError;
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::contracts::{ScheduleChange, Workspace};
use crate::workspace::dates::Term;
use serde::{Deserialize, Serialize};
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
    workspace: &Workspace,
    school: &SchoolReads,
    key: &str,
    course_id: Option<&str>,
) -> Result<ExamAssociation, RuleError> {
    let (source, courses) =
        published_source(workspace, school, key)?.ok_or(RuleError::ExamUnavailable)?;
    let conflicts = match course_id {
        Some(course_id) => {
            require_link_course(&courses, course_id)?;
            // The course is one of the exam's year.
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
        .courses
        .into_iter()
        .map(|course| ExamLinkCourse {
            id: course.meta.id.clone(),
            title: course.title.clone(),
            code: course.code.clone(),
        })
        .collect();
    Ok(ExamAssociation { courses, conflicts })
}

/// The stored correction after linking the exam to `course_id`, or to no
/// course. Choosing the course code matching would pick returns to automatic
/// matching.
pub fn linked_exam_override(
    workspace: &Workspace,
    school: &SchoolReads,
    key: &str,
    course_id: Option<&str>,
) -> Result<Option<ScheduleChange>, RuleError> {
    let (source, courses) =
        published_source(workspace, school, key)?.ok_or(RuleError::ExamUnavailable)?;
    if let Some(course_id) = course_id {
        require_link_course(&courses, course_id)?;
    }
    Ok(linked_source_override(workspace, school, &source, course_id))
}

pub(super) fn linked_source_override(
    workspace: &Workspace,
    school: &SchoolReads,
    source: &ExamView,
    course_id: Option<&str>,
) -> Option<ScheduleChange> {
    let mut change = override_base(workspace, school, source);
    let chosen = course_id != source.course_id.as_deref();
    change.course_id = chosen.then(|| course_id.unwrap_or_default().to_owned());
    change.if_personal()
}

fn require_link_course(courses: &TermCourses, course_id: &str) -> Result<(), RuleError> {
    if courses.find(course_id).is_some() {
        Ok(())
    } else {
        Err(RuleError::InvalidInput("Choose a course from the exam's quarter.".into()))
    }
}
