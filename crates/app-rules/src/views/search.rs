//! One lookup policy for lecture, assignment and published-exam filters.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::error::RuleError;
use crate::schedule::course_scope::{lecture_courses, term_courses};
use crate::schedule::exams::{exam_terms, exam_views};
use crate::schedule::school_reads::SchoolReads;
use crate::school::syllabus::{course_code_key, lms_course_code};
use crate::text::html::plain_text;
use crate::text::search::searchable;
use crate::views::course_content::course_layout;
use crate::views::course_detail::{assignment_source_html, course_rooms};
use crate::workspace::contracts::{Assignment, Course};
use crate::workspace::records::{array, text};
use crate::workspace::rows;
use serde::{Deserialize, Serialize};
use serde_json::Value;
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

/// The subject code a class of the catalog is printed under, its alias aside.
pub fn class_subject_code(code: &str) -> Option<String> {
    let parts = course_code_key(code);
    course_code_parts(&parts)?
        .get(1)
        .map(|primary| primary.as_str().to_owned())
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
    vec![
        serde_json::json!(course_code_aliases(workspace, school, course)),
        course.title.clone().into(),
        serde_json::json!(course.names),
        course.instructor.clone().into(),
    ]
}

fn compact(value: &str) -> String {
    searchable(value)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn strings(value: &Value, into: &mut Vec<String>) {
    match value {
        Value::String(value) => into.push(value.clone()),
        Value::Array(values) => values.iter().for_each(|value| strings(value, into)),
        Value::Object(values) => values.values().for_each(|value| strings(value, into)),
        _ => {}
    }
}

fn matches(fields: &[Value], query: &str) -> bool {
    let mut values = Vec::new();
    fields.iter().for_each(|value| strings(value, &mut values));
    let normalized: Vec<_> = values.iter().map(|value| searchable(value)).collect();
    let compacted: Vec<_> = values.iter().map(|value| compact(value)).collect();
    query
        .split_whitespace()
        .map(compact)
        .filter(|part| !part.is_empty())
        .all(|part| {
            compacted.iter().any(|value| value.contains(&part))
            // A single misspelling is useful for names, but never changes a
            // course identity or an automatic exam association.
            || (part.len() >= 5 && part.chars().all(|c| c.is_ascii_alphabetic())
                && normalized.iter().flat_map(|value| value.split(|c: char| !c.is_alphanumeric()))
                    .any(|word| strsim::damerau_levenshtein(word, &part) <= 1))
        })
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
    let assignment_hit = |id: &str| {
        rows::shown::<Assignment>(workspace, id).is_some_and(|assignment| {
            let source = html_field(assignment_source_html(workspace, &assignment), None);
            matches(
                &[
                    Value::String(assignment.title),
                    Value::String(assignment.details),
                    source,
                ],
                query,
            )
        })
    };
    let mut result = CourseSearch::default();
    for lesson in &layout.lessons {
        let whole = matches(
            &[
                serde_json::json!(lesson.title),
                Value::String(lesson.label.clone()),
                html_field(&lesson.summary_html, lesson.original_summary_html.as_deref()),
            ],
            query,
        );
        let items: Vec<&str> = lesson
            .items
            .iter()
            .filter(|item| {
                whole || {
                    let reader = layout.material_reader_html.get(&item.material_id);
                    matches(
                        &[
                            Value::String(item.title.clone()),
                            html_field(
                                item.body_html.as_deref().unwrap_or_default(),
                                item.original_body_html.as_deref(),
                            ),
                            reader.map_or(Value::Null, |html| {
                                html_field(&html.preferred, html.original.as_deref())
                            }),
                        ],
                        query,
                    )
                    // A forum is found by any of its posts.
                    || item.posts.iter().any(|post| {
                        matches(
                            &[
                                Value::String(post.title.clone()),
                                html_field(&post.body.preferred, post.body.original.as_deref()),
                            ],
                            query,
                        )
                    })
                }
            })
            .map(|item| item.material_id.as_str())
            .collect();
        let assignments: Vec<&String> = lesson
            .assignment_ids
            .iter()
            .filter(|id| whole || assignment_hit(id))
            .collect();
        if whole || !items.is_empty() || !assignments.is_empty() {
            result.sections.push(lesson.section);
            result
                .material_ids
                .extend(items.into_iter().map(str::to_owned));
            result
                .assignment_ids
                .extend(assignments.into_iter().cloned());
        }
    }
    result.assignment_ids.extend(
        layout
            .other_assignment_ids
            .iter()
            .filter(|id| assignment_hit(id))
            .cloned(),
    );
    Ok(Some(result))
}

pub fn lecture_search(
    workspace: &Value,
    school: &SchoolReads,
    term: Option<&str>,
    query: &str,
) -> LectureSearch {
    let courses = lecture_courses(workspace, term);
    let mut result = LectureSearch::default();
    for course in courses {
        let mut fields = course_fields(workspace, school, &course);
        for (raw, _) in course_rooms(school, &course) {
            fields.extend(school.rooms.spellings(raw).into_iter().map(Value::String));
        }
        if matches(&fields, query) {
            result.course_ids.push(course.meta.id);
        }
    }
    let assignment_courses = match term {
        Some(term) => term_courses(workspace, term),
        None => rows::all::<Course>(workspace).collect(),
    };
    let assignment_courses: std::collections::HashMap<_, _> = assignment_courses
        .into_iter()
        .map(|course| (course.meta.id.clone(), course))
        .collect();
    for assignment in rows::all::<Assignment>(workspace) {
        let course = assignment_courses.get(&assignment.course_id);
        if term.is_some() && course.is_none() {
            continue;
        }
        let mut fields = course
            .map(|course| course_fields(workspace, school, course))
            .unwrap_or_default();
        fields.push(Value::String(assignment.title));
        if matches(&fields, query) {
            result.assignment_ids.push(assignment.meta.id);
        }
    }
    let terms = term
        .map(|term| [term.to_string()].into_iter().collect())
        .unwrap_or_else(|| exam_terms(workspace, school));
    for exam in terms
        .iter()
        .flat_map(|term| exam_views(workspace, school, term))
    {
        let raw = school
            .exams
            .rows()
            .iter()
            .find(|row| row.meta.id == exam.id);
        if matches(
            &[
                Value::String(exam.code),
                Value::String(exam.title),
                serde_json::json!(school.rooms.spellings(&exam.room)),
                Value::String(exam.room_label),
                raw.map_or(Value::Null, |row| serde_json::json!(row.label)),
            ],
            query,
        ) {
            result.exam_keys.push(exam.key);
        }
    }
    result
}
