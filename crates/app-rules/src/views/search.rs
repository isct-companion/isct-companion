//! One lookup policy for lecture, assignment and published-exam filters.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::error::RuleError;
use crate::schedule::course_scope::{lecture_courses, term_courses};
use crate::schedule::exams::{exam_terms, exam_views};
use crate::schedule::school_reads::SchoolReads;
use crate::school::syllabus::{course_code_key, lms_course_code};
use crate::text::html::plain_text;
use crate::text::search::{has_words, searchable, undotted};
use crate::text::spelling::spelled_as;
use crate::views::course_content::course_layout;
use crate::views::course_detail::{assignment_source_html, course_rooms};
use crate::workspace::contracts::{Assignment, Course};
use crate::workspace::records::{array, text};
use crate::workspace::rows;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct LectureSearch {
    pub course_ids: Vec<String>,
    pub assignment_ids: Vec<String>,
    pub exam_keys: Vec<String>,
}

/// What a search inside one course finds, in Core's `CourseContent` terms.
/// A section whose own title or text matches brings all of its items and
/// assignments; otherwise only the matching ones show.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CourseSearch {
    /// `LessonContent.section` of each section with something found, in
    /// course order.
    pub sections: Vec<i32>,
    /// The items to show, by `LessonItem.material_id`.
    pub material_ids: Vec<String>,
    /// The assignments to show, in sections and outside any.
    pub assignment_ids: Vec<String>,
}

// A local course can carry two official codes and a shared class suffix.
fn course_code_parts(code: &str) -> Option<regex::Captures<'_>> {
    static PATTERN: std::sync::OnceLock<Result<regex::Regex, regex::Error>> =
        std::sync::OnceLock::new();
    PATTERN
        .get_or_init(|| {
            regex::Regex::new(
                r"^([A-Z]{2,5}\.[A-Z]{1,2}[0-9]{3})(?:\(([A-Z]{2,5}\.[A-Z]{1,2}[0-9]{3})\))?(-[0-9]+)?$",
            )
        })
        .as_ref()
        .ok()?
        .captures(code)
}

/// In `PRIMARY(ALIAS)`, the alias may be a different historical subject's
/// own code. Exclude it even if another local source lists it on its own.
pub fn subject_codes(workspace: &Value, school: &SchoolReads, course: &Course) -> Vec<String> {
    let codes = source_course_codes(workspace, school, course);
    let parts: Vec<_> = codes
        .iter()
        .filter_map(|code| course_code_parts(code))
        .collect();
    let aliases: Vec<&str> = parts
        .iter()
        .filter_map(|parts| parts.get(2).map(|alias| alias.as_str()))
        .collect();
    let mut subjects: Vec<String> = parts
        .iter()
        .filter_map(|parts| parts.get(1).map(|primary| primary.as_str()))
        .filter(|primary| !aliases.contains(primary))
        .map(str::to_owned)
        .collect();
    subjects.sort_unstable();
    subjects.dedup();
    subjects
}

fn source_course_codes(workspace: &Value, school: &SchoolReads, course: &Course) -> Vec<String> {
    let mut codes = vec![course_code_key(&course.code)];
    let offering = course.offering_id.as_deref();
    if let Some(offering) = offering.and_then(|id| school.offering(id)) {
        codes.push(course_code_key(&offering.code));
    }
    if let Some(lms) = array(workspace, "lmsCourses")
        .iter()
        .find(|lms| course.lms_course_id.is_some() && lms["lmsId"].as_u64() == course.lms_course_id)
    {
        if let Some(shortname) = text(lms, "shortname") {
            codes.push(course_code_key(&lms_course_code(shortname)));
        }
    }
    codes
}

fn course_code_aliases(workspace: &Value, school: &SchoolReads, course: &Course) -> Vec<String> {
    let mut codes = source_course_codes(workspace, school, course);
    // LMS sometimes prints two official codes in one shortname, with a
    // shared class suffix: ENT.B101(LAS.F101)-02. Both remain searchable.
    let aliases: Vec<_> = codes
        .iter()
        .filter_map(|code| course_code_parts(code))
        .filter(|parts| parts.get(2).is_some())
        .flat_map(|parts| {
            let suffix = parts.get(3).map_or("", |part| part.as_str());
            (1..=2).filter_map(move |index| {
                parts
                    .get(index)
                    .map(|part| format!("{}{suffix}", part.as_str()))
            })
        })
        .collect();
    codes.extend(aliases);
    codes.retain(|code| !code.is_empty());
    codes.sort();
    codes.dedup();
    codes
}

fn course_fields(workspace: &Value, school: &SchoolReads, course: &Course) -> Vec<Value> {
    let codes = course_code_aliases(workspace, school, course);
    let undotted: Vec<String> = codes.iter().map(|code| undotted(code)).collect();
    vec![
        codes.into(),
        undotted.into(),
        course.title.clone().into(),
        serde_json::json!(course.names),
        course.instructor.clone().into(),
    ]
}

fn strings(value: &Value, into: &mut Vec<String>) {
    match value {
        Value::String(value) => into.push(value.clone()),
        Value::Array(values) => values.iter().for_each(|value| strings(value, into)),
        Value::Object(values) => values.values().for_each(|value| strings(value, into)),
        _ => {}
    }
}

/// All the text of one thing a search can find, `searchable`.
fn haystack(fields: &[Value]) -> String {
    let mut values = Vec::new();
    fields.iter().for_each(|value| strings(value, &mut values));
    searchable(&values.join(" "))
}

/// The visible text of LMS HTML, in every language it carries: `original`
/// is the whole text when a language filter shortened `preferred`.
fn html_field(preferred: &str, original: Option<&str>) -> Value {
    Value::String(plain_text(original.unwrap_or(preferred)))
}

/// Searches one course's content: section titles and text, item titles and
/// bodies (a file's description too), and assignment titles and
/// descriptions. `None` when the course is not there.
pub(crate) fn course_search(
    workspace: &Value,
    course_id: &str,
    query: &str,
) -> Result<Option<CourseSearch>, RuleError> {
    let Some(layout) = course_layout(workspace, course_id)? else {
        return Ok(None);
    };
    let assignment = |id: &String| {
        let assignment = rows::shown::<Assignment>(workspace, id)?;
        let source = html_field(assignment_source_html(workspace, &assignment), None);
        let fields = [assignment.title.into(), assignment.details.into(), source];
        Some((id.clone(), haystack(&fields)))
    };
    let sections: Vec<SectionText> = layout
        .lessons
        .iter()
        .map(|lesson| SectionText {
            section: lesson.section,
            own: haystack(&[
                serde_json::json!(lesson.title),
                lesson.label.clone().into(),
                html_field(&lesson.summary_html, lesson.original_summary_html.as_deref()),
            ]),
            items: lesson
                .items
                .iter()
                .map(|item| {
                    let reader = layout.material_reader_html.get(&item.material_id);
                    let own = haystack(&[
                        item.title.clone().into(),
                        html_field(
                            item.body_html.as_deref().unwrap_or_default(),
                            item.original_body_html.as_deref(),
                        ),
                        reader.map_or(Value::Null, |html| {
                            html_field(&html.preferred, html.original.as_deref())
                        }),
                    ]);
                    // A forum is found by any of its posts.
                    let posts = item.posts.iter().map(|post| {
                        haystack(&[
                            post.title.clone().into(),
                            html_field(&post.body.preferred, post.body.original.as_deref()),
                        ])
                    });
                    let texts = std::iter::once(own).chain(posts).collect();
                    (item.material_id.clone(), texts)
                })
                .collect(),
            assignments: lesson
                .assignment_ids
                .iter()
                .filter_map(assignment)
                .collect(),
        })
        .collect();
    let others: Vec<(String, String)> = layout
        .other_assignment_ids
        .iter()
        .filter_map(assignment)
        .collect();
    let texts: Vec<&str> = sections
        .iter()
        .flat_map(SectionText::texts)
        .chain(others.iter().map(|(_, text)| text.as_str()))
        .collect();
    let typed = spelled_as(query, &texts);
    let found = |text: &String| has_words(&[text], &typed);
    let mut result = CourseSearch::default();
    for section in &sections {
        let whole = found(&section.own);
        let items = section.items.iter();
        let items = items.filter(|(_, texts)| whole || texts.iter().any(found));
        let items: Vec<String> = items.map(|(id, _)| id.clone()).collect();
        let assignments = section.assignments.iter();
        let assignments = assignments.filter(|(_, text)| whole || found(text));
        let assignments: Vec<String> = assignments.map(|(id, _)| id.clone()).collect();
        if whole || !items.is_empty() || !assignments.is_empty() {
            result.sections.push(section.section);
            result.material_ids.extend(items);
            result.assignment_ids.extend(assignments);
        }
    }
    let others = others.into_iter().filter(|(_, text)| found(text));
    result.assignment_ids.extend(others.map(|(id, _)| id));
    Ok(Some(result))
}

/// One section of a course as it is searched.
struct SectionText {
    section: i32,
    own: String,
    items: Vec<(String, Vec<String>)>,
    assignments: Vec<(String, String)>,
}

impl SectionText {
    fn texts(&self) -> impl Iterator<Item = &str> {
        let items = self.items.iter().flat_map(|(_, texts)| texts);
        let assignments = self.assignments.iter().map(|(_, text)| text);
        std::iter::once(&self.own)
            .chain(items)
            .chain(assignments)
            .map(String::as_str)
    }
}

pub fn lecture_search(
    workspace: &Value,
    school: &SchoolReads,
    term: Option<&str>,
    query: &str,
) -> LectureSearch {
    let courses: Vec<(String, String)> = lecture_courses(workspace, term)
        .into_iter()
        .map(|course| {
            let mut fields = course_fields(workspace, school, &course);
            for (raw, _) in course_rooms(school, &course) {
                fields.extend(school.rooms.spellings(raw).into_iter().map(Value::String));
            }
            (course.meta.id, haystack(&fields))
        })
        .collect();
    let assignment_courses = match term {
        Some(term) => term_courses(workspace, term),
        None => rows::all::<Course>(workspace).collect(),
    };
    let assignment_courses: HashMap<String, String> = assignment_courses
        .into_iter()
        .map(|course| {
            let text = haystack(&course_fields(workspace, school, &course));
            (course.meta.id, text)
        })
        .collect();
    let assignments: Vec<(String, String)> = rows::all::<Assignment>(workspace)
        .filter_map(|assignment| {
            let course = assignment_courses.get(&assignment.course_id);
            if term.is_some() && course.is_none() {
                return None;
            }
            let title = searchable(&assignment.title);
            let text = course.map_or(title.clone(), |course| format!("{course} {title}"));
            Some((assignment.meta.id, text))
        })
        .collect();
    let terms = term
        .map(|term| [term.to_string()].into_iter().collect())
        .unwrap_or_else(|| exam_terms(workspace, school));
    let exams: Vec<(String, String)> = terms
        .iter()
        .flat_map(|term| exam_views(workspace, school, term))
        .map(|exam| {
            let raw = school
                .exams
                .rows()
                .iter()
                .find(|row| row.meta.id == exam.id);
            let fields = [
                undotted(&exam.code).into(),
                exam.code.into(),
                exam.title.into(),
                serde_json::json!(school.rooms.spellings(&exam.room)),
                exam.room_label.into(),
                raw.map_or(Value::Null, |row| serde_json::json!(row.label)),
            ];
            (exam.key, haystack(&fields))
        })
        .collect();
    let texts = courses.iter().chain(&assignments).chain(&exams);
    let texts: Vec<&str> = texts.map(|(_, text)| text.as_str()).collect();
    let typed = spelled_as(query, &texts);
    let found = |entries: &[(String, String)]| -> Vec<String> {
        let entries = entries
            .iter()
            .filter(|(_, text)| has_words(&[text], &typed));
        entries.map(|(id, _)| id.clone()).collect()
    };
    LectureSearch {
        course_ids: found(&courses),
        assignment_ids: found(&assignments),
        exam_keys: found(&exams),
    }
}
