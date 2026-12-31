//! One lookup policy for lecture, assignment and published-exam filters.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::error::RuleError;
use crate::schedule::course_scope::{lecture_courses, term_courses};
use crate::schedule::exams::{exam_terms, exam_views};
use crate::schedule::school_reads::SchoolReads;
use crate::school::syllabus::{course_code_key, lms_course_code, normalized};
use crate::text::html::plain_text;
use crate::text::locale::Localized;
use crate::views::course_content::{course_layout, CoursePost, LessonContent, LessonItem};
use crate::views::course_detail::{assignment_source_html, course_rooms};
use crate::views::lms_html::LmsTextVariants;
use crate::workspace::contracts::{Course, Workspace};
use crate::workspace::rows;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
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
pub fn subject_codes(workspace: &Workspace, school: &SchoolReads, course: &Course) -> Vec<String> {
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

fn source_course_codes(
    workspace: &Workspace,
    school: &SchoolReads,
    course: &Course,
) -> Vec<String> {
    let mut codes = vec![course_code_key(&course.code)];
    let offering = course.offering_id.as_deref();
    if let Some(offering) = offering.and_then(|id| school.offering(id)) {
        codes.push(course_code_key(&offering.code));
    }
    let mut listed = workspace.lms_courses.iter();
    if let Some(lms) = listed.find(|lms| Some(lms.lms_id) == course.lms_course_id) {
        codes.push(course_code_key(&lms_course_code(&lms.shortname)));
    }
    codes
}

fn course_code_aliases(
    workspace: &Workspace,
    school: &SchoolReads,
    course: &Course,
) -> Vec<String> {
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

fn course_fields(workspace: &Workspace, school: &SchoolReads, course: &Course) -> Vec<String> {
    let mut fields = course_code_aliases(workspace, school, course);
    fields.extend([course.title.clone(), course.instructor.clone()]);
    if let Some(names) = &course.names {
        fields.extend(in_languages(&names.title).chain(in_languages(&names.instructor)));
    }
    fields
}

fn in_languages(name: &Localized) -> impl Iterator<Item = String> {
    [name.ja.clone(), name.en.clone()].into_iter().flatten()
}

fn compact(value: &str) -> String {
    normalized(value)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn matches(fields: &[String], query: &str) -> bool {
    let normalized: Vec<_> = fields.iter().map(|field| normalized(field)).collect();
    let compacted: Vec<_> = fields.iter().map(|field| compact(field)).collect();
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
fn html_field(preferred: &str, original: Option<&str>) -> String {
    plain_text(original.unwrap_or(preferred))
}

/// Searches one course's content: section titles and text, item titles and
/// bodies (a file's description too), and assignment titles and
/// descriptions. `None` when the course is not there.
pub(crate) fn course_search(
    workspace: &Workspace,
    course_id: &str,
    query: &str,
) -> Result<Option<CourseSearch>, RuleError> {
    let Some(layout) = course_layout(workspace, course_id)? else {
        return Ok(None);
    };
    let hit = |fields: &[String]| matches(fields, query);
    let item_hit = |item: &&LessonItem| {
        let reader = layout.material_reader_html.get(&item.material_id);
        hit(&item.fields(reader)) || item.posts.iter().any(|post| hit(&post.fields()))
    };
    let assignment_hit = |id: &&String| {
        rows::by_id(&workspace.assignments, id).is_some_and(|assignment| {
            let source = html_field(assignment_source_html(workspace, assignment), None);
            hit(&[assignment.title.clone(), assignment.details.clone(), source])
        })
    };

    let mut result = CourseSearch::default();
    for lesson in &layout.lessons {
        let whole = hit(&lesson.fields());
        let items = lesson.items.iter().filter(|item| whole || item_hit(item));
        let items: Vec<_> = items.map(|item| item.material_id.clone()).collect();
        let assignments = lesson.assignment_ids.iter();
        let assignments = assignments.filter(|id| whole || assignment_hit(id));
        let assignments: Vec<_> = assignments.cloned().collect();
        if whole || !items.is_empty() || !assignments.is_empty() {
            result.sections.push(lesson.section);
            result.material_ids.extend(items);
            result.assignment_ids.extend(assignments);
        }
    }
    let others = layout.other_assignment_ids.iter();
    result
        .assignment_ids
        .extend(others.filter(assignment_hit).cloned());
    Ok(Some(result))
}

impl LessonContent {
    /// What a search finds a whole section by.
    fn fields(&self) -> [String; 3] {
        [
            self.title.clone().unwrap_or_default(),
            self.label.clone(),
            html_field(&self.summary_html, self.original_summary_html.as_deref()),
        ]
    }
}

impl LessonItem {
    /// What a search finds an item by. A forum is found by any of its posts.
    fn fields(&self, reader: Option<&LmsTextVariants>) -> [String; 3] {
        let body = self.body_html.as_deref().unwrap_or_default();
        [
            self.title.clone(),
            html_field(body, self.original_body_html.as_deref()),
            reader.map_or_else(String::new, LmsTextVariants::field),
        ]
    }
}

impl CoursePost {
    fn fields(&self) -> [String; 2] {
        [self.title.clone(), self.body.field()]
    }
}

impl LmsTextVariants {
    fn field(&self) -> String {
        html_field(&self.preferred, self.original.as_deref())
    }
}

/// Finds courses, assignments and exams, of `term` or of every quarter.
pub fn lecture_search(
    workspace: &Workspace,
    school: &SchoolReads,
    term: Option<&str>,
    query: &str,
) -> LectureSearch {
    LectureSearch {
        course_ids: find_courses(workspace, school, term, query),
        assignment_ids: find_assignments(workspace, school, term, query),
        exam_keys: find_exams(workspace, school, term, query),
    }
}

fn find_courses(
    workspace: &Workspace,
    school: &SchoolReads,
    term: Option<&str>,
    query: &str,
) -> Vec<String> {
    let mut found = Vec::new();
    for course in lecture_courses(workspace, term) {
        let mut fields = course_fields(workspace, school, course);
        for (raw, _) in course_rooms(school, course) {
            fields.extend(school.rooms.spellings(raw));
        }
        if matches(&fields, query) {
            found.push(course.meta.id.clone());
        }
    }
    found
}

fn find_assignments(
    workspace: &Workspace,
    school: &SchoolReads,
    term: Option<&str>,
    query: &str,
) -> Vec<String> {
    let courses = match term {
        Some(term) => term_courses(workspace, term),
        None => rows::visible(&workspace.courses).collect(),
    };
    let courses = courses.into_iter();
    let courses: HashMap<_, _> = courses
        .map(|course| (course.meta.id.as_str(), course))
        .collect();
    let mut found = Vec::new();
    for assignment in rows::visible(&workspace.assignments) {
        let course = courses.get(assignment.course_id.as_str());
        if term.is_some() && course.is_none() {
            continue;
        }
        let fields = course.map(|course| course_fields(workspace, school, course));
        let mut fields = fields.unwrap_or_default();
        fields.push(assignment.title.clone());
        if matches(&fields, query) {
            found.push(assignment.meta.id.clone());
        }
    }
    found
}

fn find_exams(
    workspace: &Workspace,
    school: &SchoolReads,
    term: Option<&str>,
    query: &str,
) -> Vec<String> {
    let terms = match term {
        Some(term) => BTreeSet::from([term.to_owned()]),
        None => exam_terms(workspace, school),
    };
    let mut found = Vec::new();
    for exam in terms
        .iter()
        .flat_map(|term| exam_views(workspace, school, term))
    {
        let mut rows = school.exams.rows().iter();
        let published = rows.find(|row| row.meta.id == exam.id);
        let mut fields = vec![exam.code, exam.title, exam.room_label];
        fields.extend(school.rooms.spellings(&exam.room));
        fields.extend(
            published
                .into_iter()
                .flat_map(|row| in_languages(&row.label)),
        );
        if matches(&fields, query) {
            found.push(exam.key);
        }
    }
    found
}
