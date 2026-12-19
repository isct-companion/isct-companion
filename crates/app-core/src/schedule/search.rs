//! One lookup policy for lecture, assignment and published-exam filters.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use super::{exam_views, SchoolReads};
use app_rules::school::syllabus::lms_course_code;
use app_rules::text::html::plain_text;
use app_rules::workspace::records::{array, text, visible, visible_by_id};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;
use unicode_normalization::UnicodeNormalization;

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

fn normalized(value: &str) -> String {
    value.nfkc().flat_map(char::to_lowercase).collect()
}

pub(super) fn course_code_key(code: &str) -> String {
    code.nfkc().collect::<String>().trim().to_uppercase()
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
pub(crate) fn subject_codes(
    workspace: &Value,
    school: &SchoolReads,
    course: &Value,
) -> Vec<String> {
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

fn source_course_codes(workspace: &Value, school: &SchoolReads, course: &Value) -> Vec<String> {
    let mut codes: Vec<_> = text(course, "code")
        .into_iter()
        .map(course_code_key)
        .collect();
    if let Some(offering) = text(course, "offeringId").and_then(|id| school.offering(id)) {
        codes.push(course_code_key(&offering.code));
    }
    if let Some(lms) = array(workspace, "lmsCourses")
        .iter()
        .find(|lms| lms["lmsId"].is_number() && lms["lmsId"] == course["lmsCourseId"])
    {
        if let Some(shortname) = text(lms, "shortname") {
            codes.push(course_code_key(&lms_course_code(shortname)));
        }
    }
    codes
}

fn course_code_aliases(workspace: &Value, school: &SchoolReads, course: &Value) -> Vec<String> {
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

fn course_fields(workspace: &Value, school: &SchoolReads, course: &Value) -> Vec<Value> {
    vec![
        serde_json::json!(course_code_aliases(workspace, school, course)),
        course["title"].clone(),
        course["names"].clone(),
        course["instructor"].clone(),
    ]
}

fn compact(value: &str) -> String {
    normalized(value)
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
    let normalized: Vec<_> = values.iter().map(|value| normalized(value)).collect();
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
pub(super) fn course_search(
    workspace: &Value,
    course_id: &str,
    query: &str,
) -> Result<Option<CourseSearch>, super::ScheduleError> {
    let Some(layout) = super::course_content::course_layout(workspace, course_id)? else {
        return Ok(None);
    };
    let assignment_hit = |id: &str| {
        visible_by_id(workspace, "assignments", id).is_some_and(|assignment| {
            matches(
                &[
                    assignment["title"].clone(),
                    assignment["details"].clone(),
                    html_field(
                        super::course_detail::assignment_source_html(workspace, assignment),
                        None,
                    ),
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
                html_field(
                    &lesson.summary_html,
                    lesson.original_summary_html.as_deref(),
                ),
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

pub(super) fn lecture_search(
    workspace: &Value,
    school: &SchoolReads,
    term: Option<&str>,
    query: &str,
) -> LectureSearch {
    let courses = super::course_scope::lecture_courses(workspace, term);
    let mut result = LectureSearch::default();
    for course in &courses {
        let mut fields = course_fields(workspace, school, course);
        for (raw, _) in super::course_detail::course_rooms(school, course) {
            fields.extend(school.rooms.spellings(raw).into_iter().map(Value::String));
        }
        if matches(&fields, query) {
            if let Some(id) = text(course, "id") {
                result.course_ids.push(id.into());
            }
        }
    }
    let assignment_courses = match term {
        Some(term) => super::term_courses(workspace, term),
        None => array(workspace, "courses")
            .iter()
            .filter(|row| visible(row))
            .collect(),
    };
    let assignment_courses: std::collections::HashMap<_, _> = assignment_courses
        .into_iter()
        .filter_map(|row| Some((text(row, "id")?, row)))
        .collect();
    for assignment in array(workspace, "assignments")
        .iter()
        .filter(|row| visible(row))
    {
        let course = text(assignment, "courseId").and_then(|id| assignment_courses.get(id));
        if term.is_some() && course.is_none() {
            continue;
        }
        let mut fields = course
            .map(|course| course_fields(workspace, school, course))
            .unwrap_or_default();
        fields.push(assignment["title"].clone());
        if matches(&fields, query) {
            if let Some(id) = text(assignment, "id") {
                result.assignment_ids.push(id.into());
            }
        }
    }
    let terms = term
        .map(|term| [term.to_string()].into_iter().collect())
        .unwrap_or_else(|| super::exams::exam_terms(workspace, school));
    for exam in terms
        .iter()
        .flat_map(|term| exam_views(workspace, school, term))
    {
        let raw = school
            .exams
            .rows()
            .iter()
            .find(|row| text(row, "id") == Some(exam.id.as_str()));
        if matches(
            &[
                Value::String(exam.code),
                Value::String(exam.title),
                serde_json::json!(school.rooms.spellings(&exam.room)),
                Value::String(exam.room_label),
                raw.map(|row| row["label"].clone()).unwrap_or(Value::Null),
            ],
            query,
        ) {
            result.exam_keys.push(exam.key);
        }
    }
    result
}
