//! The person's own courses as subjects: which subject a course is, its
//! teachers and year, the courses to review and the mark the school recorded.
use super::model::{ReviewDraft, TakenCourse};
use crate::error::RuleError;
use crate::schedule::{course_scope::enrolments, school_reads::SchoolReads};
use crate::school::subjects::SubjectIndex;
use crate::text::locale::ContentLanguage;
use crate::views::search::subject_codes;
use crate::workspace::{
    contracts::Course,
    records::{array, text, visible},
    rows,
};
use serde_json::Value;
use std::collections::BTreeSet;

pub struct CourseSubject {
    pub course_id: String,
    pub subject: Option<String>,
    pub title: String,
    /// The Japanese title, by which the rules know a kind of course.
    title_ja: String,
    pub teachers: Vec<String>,
    pub year: Option<u16>,
    pub term: String,
}

/// Whether the catalog names a teacher, not "each teacher", which it prints
/// with a space and without.
pub(crate) fn names_someone(name: &str) -> bool {
    !matches!(name, "" | "各教員" | "各 教員")
}

/// The teachers among a class's Japanese names, each once: the catalog lists
/// some twice.
fn teachers<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    names
        .map(str::trim)
        .filter(|name| names_someone(name) && seen.insert(*name))
        .map(str::to_owned)
        .collect()
}

fn describe(
    workspace: &Value,
    school: &SchoolReads,
    index: &SubjectIndex,
    course: Course,
) -> CourseSubject {
    let codes = subject_codes(workspace, school, &course);
    let names = course.names.as_ref().map(|names| &names.title);
    let shown = names.and_then(|names| names.pick(ContentLanguage::of(workspace)));
    let japanese = names.and_then(|names| names.ja.as_deref());
    CourseSubject {
        subject: codes
            .iter()
            .find_map(|code| index.subject(code).map(str::to_owned)),
        title: shown.unwrap_or(&course.title).to_owned(),
        title_ja: japanese.unwrap_or(&course.title).to_owned(),
        teachers: teachers(
            course
                .names
                .as_ref()
                .and_then(|names| names.instructor.ja.as_deref())
                .unwrap_or(&course.instructor)
                .split(" / "),
        ),
        year: course
            .offering_id
            .as_deref()
            .and_then(|id| id.get(..4)?.parse().ok()),
        term: course.term_id,
        course_id: course.meta.id,
    }
}

/// The course a page or a form was opened from.
pub fn course_subject(
    workspace: &Value,
    school: &SchoolReads,
    index: &SubjectIndex,
    course_id: &str,
) -> Result<Option<CourseSubject>, RuleError> {
    let course = rows::by_id::<Course>(workspace, course_id)?;
    Ok(course.map(|course| describe(workspace, school, index, course)))
}

/// A class of the catalog that is not on the timetable, as a page about it
/// needs it.
pub fn class_subject(
    offering: &Value,
    index: &SubjectIndex,
    language: ContentLanguage,
) -> CourseSubject {
    let title = |lang| offering["title"][lang].as_str().unwrap_or_default();
    let names = array(offering, "instructors").iter();
    CourseSubject {
        course_id: offering["id"].as_str().unwrap_or_default().to_owned(),
        subject: index
            .offering(offering["code"].as_str().unwrap_or_default())
            .map(str::to_owned),
        title: title(language.code()).to_owned(),
        title_ja: title("ja").to_owned(),
        teachers: teachers(names.filter_map(|name| name["ja"].as_str())),
        year: offering["year"]
            .as_u64()
            .and_then(|year| year.try_into().ok()),
        term: String::new(),
    }
}

/// Research, seminars and stays abroad review a supervisor, not a course.
fn reviewable(course: &CourseSubject) -> bool {
    !["研究", "講究", "派遣", "特定課題"]
        .iter()
        .any(|word| course.title_ja.contains(word))
}

/// Every course the person was enrolled in, latest quarter first.
fn taken(workspace: &Value, school: &SchoolReads, index: &SubjectIndex) -> Vec<CourseSubject> {
    let mut taken: Vec<CourseSubject> = enrolments(workspace)
        .filter_map(|enrolment| {
            let course = rows::shown::<Course>(workspace, &enrolment.course_id)?;
            let described = describe(workspace, school, index, course);
            Some(CourseSubject {
                term: enrolment.term_id,
                ..described
            })
        })
        .filter(reviewable)
        .collect();
    taken.sort_by(|a, b| b.term.cmp(&a.term).then_with(|| a.title.cmp(&b.title)));
    taken
}

pub fn taken_courses(
    workspace: &Value,
    school: &SchoolReads,
    index: &SubjectIndex,
    reviewed: &[String],
) -> Vec<TakenCourse> {
    let mut seen = BTreeSet::new();
    taken(workspace, school, index)
        .into_iter()
        .map(|course| {
            let subject = course.subject.as_ref();
            let reviewed = subject.is_some_and(|subject| reviewed.contains(subject));
            let last = subject.is_some_and(|subject| seen.insert(subject.clone()));
            TakenCourse {
                reviewed,
                quick: last && !reviewed,
                own_score: own_score(workspace, index, &course),
                draft: ReviewDraft {
                    subject: subject.cloned().unwrap_or_default(),
                    year: course.year,
                    teachers: Some(course.teachers.clone()).filter(|names| !names.is_empty()),
                    ..ReviewDraft::default()
                },
                term: course.term,
                course_id: course.course_id,
                subject: course.subject,
                title: course.title,
                teachers: course.teachers,
                year: course.year,
            }
        })
        .collect()
}

/// The quarter "review my courses" opens at: this one, or the last one before
/// it with courses.
pub fn taken_term(workspace: &Value, taken: &[TakenCourse]) -> Option<String> {
    let current = text(workspace, "currentTerm").unwrap_or_default();
    let past = taken.iter().find(|course| course.term.as_str() <= current);
    past.or(taken.first()).map(|course| course.term.clone())
}

/// The subjects the person takes this quarter, for the list's start.
pub fn current_subjects(
    workspace: &Value,
    school: &SchoolReads,
    index: &SubjectIndex,
) -> Vec<String> {
    let current = text(workspace, "currentTerm").unwrap_or_default();
    taken(workspace, school, index)
        .into_iter()
        .filter(|course| course.term == current)
        .filter_map(|course| course.subject)
        .collect()
}

/// The class of a subject the person took last, for a form opened from the
/// list.
pub fn taken_subject(
    workspace: &Value,
    school: &SchoolReads,
    index: &SubjectIndex,
    subject: &str,
) -> Option<CourseSubject> {
    taken(workspace, school, index)
        .into_iter()
        .find(|course| course.subject.as_deref() == Some(subject))
}

/// The mark the school recorded for `course`: by its code, or by its Japanese
/// name where the page prints no code (graduate school), in the course's
/// academic year. None when two results fit, or the result is not a mark out
/// of 100.
pub fn own_score(workspace: &Value, index: &SubjectIndex, course: &CourseSubject) -> Option<u8> {
    let year = course.year?;
    let same_course = |row: &&Value| match text(row, "code").filter(|code| !code.is_empty()) {
        Some(code) => course.subject.is_some() && index.subject(code) == course.subject.as_deref(),
        None => text(row, "title").is_some_and(|title| title.trim() == course.title_ja),
    };
    // A fourth quarter's results are dated in the next calendar year.
    let same_year = |row: &&Value| {
        let completed = text(row, "completed").and_then(|date| date.get(..4)?.parse::<u16>().ok());
        completed.is_some_and(|completed| completed == year || completed == year + 1)
    };
    let mut results = array(workspace, "grades")
        .iter()
        .filter(|row| visible(row))
        .filter(same_course)
        .filter(same_year);
    match (results.next(), results.next()) {
        (Some(row), None) => text(row, "result")
            .and_then(|result| result.trim().parse::<u8>().ok())
            .filter(|mark| *mark <= 100),
        _ => None,
    }
}
