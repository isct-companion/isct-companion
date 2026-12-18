//! The person's own courses as subjects: which subject a course is, its
//! teachers and year, and the courses to review.
use super::{
    model::{ReviewDraft, TakenCourse},
    ReviewError,
};
use crate::{
    data::DataStore,
    schedule::{array, enrolled, text, visible, visible_by_id},
};
use serde_json::Value;

pub(super) struct CourseSubject {
    pub(super) subject: Option<String>,
    pub(super) title: String,
    pub(super) teachers: Vec<String>,
    pub(super) year: Option<u16>,
    pub(super) term: Option<String>,
}

/// Japanese teacher names as the catalog prints them.
fn teachers(course: &Value) -> Vec<String> {
    course
        .pointer("/names/instructor/ja")
        .and_then(Value::as_str)
        .or_else(|| text(course, "instructor"))
        .unwrap_or_default()
        .split(" / ")
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != "各教員")
        .map(str::to_owned)
        .collect()
}

fn describe(
    workspace: &Value,
    school: &crate::schedule::SchoolReads,
    index: &crate::course_query::SubjectIndex,
    course: &Value,
) -> CourseSubject {
    let subject = crate::schedule::subject_codes(workspace, school, course)
        .iter()
        .find_map(|code| index.subject(code).map(str::to_owned));
    let year = text(course, "offeringId")
        .and_then(|id| id.get(..4))
        .and_then(|year| year.parse().ok());
    CourseSubject {
        subject,
        title: crate::locale::pick(course.pointer("/names/title"), crate::locale::ContentLanguage::of(workspace))
            .or_else(|| text(course, "title"))
            .unwrap_or_default()
            .to_owned(),
        teachers: teachers(course),
        year,
        term: None,
    }
}

pub(super) fn course_subject(store: &DataStore, course_id: &str) -> Result<CourseSubject, ReviewError> {
    let (workspace, school, _) = store
        .view(&["courses", "lmsCourses"].into())
        .map_err(|_| ReviewError::Storage)?;
    let course = visible_by_id(&workspace, "courses", course_id).ok_or(ReviewError::NotFound)?;
    let index = store.subject_index().map_err(|_| ReviewError::Storage)?;
    Ok(describe(&workspace, &school, &index, course))
}

/// Research, seminars and stays abroad review a supervisor, not a course.
fn reviewable(title: &str) -> bool {
    !["研究", "講究", "派遣", "特定課題"].iter().any(|word| title.contains(word))
}

/// Every course the person was enrolled in, latest term first.
pub(super) fn taken(store: &DataStore) -> Result<Vec<(String, CourseSubject, String)>, ReviewError> {
    let (workspace, school, _) = store
        .view(&["courses", "lmsCourses", "memberships"].into())
        .map_err(|_| ReviewError::Storage)?;
    let index = store.subject_index().map_err(|_| ReviewError::Storage)?;
    let mut taken: Vec<(String, CourseSubject, String)> = array(&workspace, "memberships")
        .iter()
        .filter(|membership| enrolled(membership))
        .filter_map(|membership| {
            let course = visible_by_id(&workspace, "courses", text(membership, "courseId")?)?;
            visible(course).then_some(())?;
            let mut described = describe(&workspace, &school, &index, course);
            described.term = text(membership, "termId").map(str::to_owned);
            reviewable(&described.title).then(|| {
                (described.term.clone().unwrap_or_default(), described, text(course, "id").unwrap_or_default().to_owned())
            })
        })
        .collect();
    taken.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.title.cmp(&right.1.title)));
    Ok(taken)
}

pub(super) fn taken_courses(
    store: &DataStore,
    reviewed: &[String],
) -> Result<Vec<TakenCourse>, ReviewError> {
    Ok(taken(store)?
        .into_iter()
        .map(|(term, course, course_id)| TakenCourse {
            reviewed: course.subject.as_ref().is_some_and(|subject| reviewed.contains(subject)),
            draft: ReviewDraft {
                subject: course.subject.clone().unwrap_or_default(),
                year: course.year,
                teachers: Some(course.teachers.clone()).filter(|names| !names.is_empty()),
                ..ReviewDraft::default()
            },
            term,
            course_id,
            subject: course.subject,
            title: course.title,
            teachers: course.teachers,
            year: course.year,
        })
        .collect())
}

/// The subjects the person takes this quarter, for the list's start.
pub(super) fn current_subjects(store: &DataStore) -> Result<Vec<String>, ReviewError> {
    let (workspace, _, _) = store.view(&["courses"].into()).map_err(|_| ReviewError::Storage)?;
    let current = text(&workspace, "currentTerm").unwrap_or_default().to_owned();
    Ok(taken(store)?
        .into_iter()
        .filter(|(term, _, _)| *term == current)
        .filter_map(|(_, course, _)| course.subject)
        .collect())
}
