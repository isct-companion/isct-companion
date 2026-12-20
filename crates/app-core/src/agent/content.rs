//! Tools that answer what the app's course page, search and calendar page
//! show, from Core's own queries.
use super::dto::{self, pick, pick_all, wire_name};
use super::registry::{Effect, Tool};
use super::{non_empty, parse_term, text, visible_rows, AgentError, Context};
use crate::read_models::schedule;
use app_rules::{
    schedule::{exams, lesson_plan},
    text::html::plain_text,
    views::query::{WorkspaceQuery, WorkspaceQueryResult},
    workspace::changes::WorkspaceChange as W,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

fn unexpected() -> AgentError {
    AgentError::Compatibility("Core answered another query".into())
}

pub(super) struct CourseContent;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct CourseArgs {
    /// A course's `id` in `courses`.
    course_id: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ContentAnswer {
    course_id: String,
    /// The course's LMS sections, its lessons among them, in order.
    lessons: Vec<Lesson>,
    /// Assignments set outside any section.
    other_assignment_ids: Vec<String>,
    /// The `section` the course has reached.
    #[serde(skip_serializing_if = "Option::is_none")]
    current_section: Option<i32>,
    /// Every class of the course's quarters, with the lesson each one is.
    classes: Vec<Class>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Lesson {
    /// The LMS section's number; 0 is the general section.
    section: i32,
    /// The LMS section's id, which `record_lesson` and the notes tools take.
    #[serde(skip_serializing_if = "Option::is_none")]
    section_id: Option<u64>,
    label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    /// The section's own text.
    #[serde(skip_serializing_if = "String::is_empty")]
    text: String,
    items: Vec<Item>,
    assignment_ids: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    kind: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    posts: Vec<Post>,
    /// Its LMS page or file.
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Post {
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    posted_at: Option<String>,
    text: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Class {
    /// The class's start, RFC 3339: what `record_lesson` names.
    occurrence: String,
    date: String,
    start_time: String,
    end_time: String,
    /// The lesson it is, by `sectionId`.
    #[serde(skip_serializing_if = "Option::is_none")]
    section_id: Option<u64>,
    /// class, added (by the person), quiz, exam, cancelled or closed (by the
    /// school calendar).
    status: String,
    /// It has begun.
    held: bool,
    /// Its sessions, as `mark_session` and `edit_class_days` name them.
    keys: Vec<String>,
}

impl From<lesson_plan::ClassLesson> for Class {
    fn from(class: lesson_plan::ClassLesson) -> Self {
        Self {
            occurrence: class.occurrence,
            date: class.date,
            start_time: class.start_time,
            end_time: class.end_time,
            section_id: class.section_id,
            status: wire_name(&class.status),
            held: class.held,
            keys: class.keys,
        }
    }
}

impl Tool for CourseContent {
    const NAME: &'static str = "course_content";
    const DESCRIPTION: &'static str = "One course lesson by lesson, as the app's course page lays it out: each LMS section's text, files, links, announcements and assignments; every class day with the lesson it is and whether it takes place; and the lesson the course has reached.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[
        W::Courses,
        W::Registrations,
        W::Finder,
        W::Calendar,
        W::Materials,
        W::Assignments,
        W::Exams,
        W::Plans,
        W::Events,
        W::Subscriptions,
        W::Settings,
    ];
    type Args = CourseArgs;
    type Output = ContentAnswer;

    fn run(cx: &Context<'_>, args: CourseArgs) -> Result<ContentAnswer, AgentError> {
        let course_id = non_empty(&args.course_id, "courseId")?.to_owned();
        let (workspace, school) = cx.view()?;
        let query = WorkspaceQuery::CourseContent {
            course_id,
            now: cx.now.to_rfc3339(),
        };
        let WorkspaceQueryResult::CourseContent(content) =
            schedule::query(&workspace, &school, query)?
        else {
            return Err(unexpected());
        };
        let content = content.ok_or("course was not found")?;
        Ok(ContentAnswer {
            course_id: content.course_id,
            lessons: content
                .lessons
                .into_iter()
                .map(|lesson| Lesson {
                    section: lesson.section,
                    section_id: lesson.section_id,
                    label: lesson.label,
                    title: lesson.title,
                    text: plain_text(
                        lesson
                            .original_summary_html
                            .as_deref()
                            .unwrap_or(&lesson.summary_html),
                    ),
                    items: lesson
                        .items
                        .into_iter()
                        .map(|item| Item {
                            id: item.material_id,
                            kind: wire_name(&item.kind),
                            title: item.title,
                            text: item
                                .original_body_html
                                .or(item.body_html)
                                .map(|html| plain_text(&html))
                                .filter(|text| !text.is_empty()),
                            posts: item
                                .posts
                                .into_iter()
                                .map(|post| Post {
                                    title: post.title,
                                    posted_at: post.posted_at,
                                    text: plain_text(
                                        &post.body.original.unwrap_or(post.body.preferred),
                                    ),
                                })
                                .collect(),
                            url: item.source,
                        })
                        .collect(),
                    assignment_ids: lesson.assignment_ids,
                })
                .collect(),
            other_assignment_ids: content.other_assignment_ids,
            current_section: content.current_section,
            classes: content.classes.into_iter().map(Class::from).collect(),
        })
    }
}

pub(super) struct LectureSearch;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SearchArgs {
    /// Words of a course's title, code, teacher or room, or of an assignment.
    query: String,
    /// YYYY-nQ; every quarter when left out.
    #[serde(default)]
    term: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct SearchAnswer {
    courses: Vec<FoundCourse>,
    assignments: Vec<FoundAssignment>,
    exams: Vec<dto::Exam>,
}

#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
struct FoundCourse {
    id: String,
    term_id: String,
    code: String,
    title: String,
    instructor: String,
}

#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
struct FoundAssignment {
    id: String,
    course_id: String,
    title: String,
    /// RFC 3339 with offset.
    #[serde(skip_serializing_if = "Option::is_none")]
    due_at: Option<String>,
}

impl Tool for LectureSearch {
    const NAME: &'static str = "lecture_search";
    const DESCRIPTION: &'static str = "Find the person's own courses, assignments and exams by words, in one quarter or all of them. For courses they do not take, use search_catalog.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[
        W::Courses,
        W::Registrations,
        W::Finder,
        W::Calendar,
        W::Materials,
        W::Assignments,
        W::Exams,
        W::Plans,
        W::Subscriptions,
        W::Settings,
    ];
    type Args = SearchArgs;
    type Output = SearchAnswer;

    fn run(cx: &Context<'_>, args: SearchArgs) -> Result<SearchAnswer, AgentError> {
        let query = non_empty(&args.query, "query")?.to_owned();
        if let Some(term) = &args.term {
            parse_term(term)?;
        }
        let (workspace, school) = cx.view()?;
        let terms = match &args.term {
            Some(term) => [term.clone()].into(),
            None => exams::exam_terms(&workspace, &school),
        };
        let query = WorkspaceQuery::LectureSearch {
            term: args.term,
            query,
        };
        let WorkspaceQueryResult::LectureSearch(found) =
            schedule::query(&workspace, &school, query)?
        else {
            return Err(unexpected());
        };
        let rows = |field: &str, ids: &[String]| -> Vec<Value> {
            visible_rows(&workspace, field)
                .into_iter()
                .filter(|row| text(row, "id").is_some_and(|id| ids.iter().any(|found| found == id)))
                .collect()
        };
        Ok(SearchAnswer {
            courses: pick_all(&rows("courses", &found.course_ids))?,
            assignments: pick_all(&rows("assignments", &found.assignment_ids))?,
            exams: terms
                .iter()
                .flat_map(|term| exams::exam_views(&workspace, &school, term))
                .filter(|exam| found.exam_keys.contains(&exam.key))
                .map(dto::Exam::from)
                .collect(),
        })
    }
}

pub(super) struct AcademicYear;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct YearArgs {
    /// The academic year, which starts in April.
    year: i32,
}

#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct YearAnswer {
    year: i32,
    /// Whether the school's calendar for the year is stored.
    published: bool,
    quarters: Vec<YearQuarter>,
    /// Holidays, breaks, days without classes and replacement days.
    days: Vec<YearDay>,
    important_dates: Vec<dto::ImportantDate>,
}

#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
struct YearQuarter {
    quarter: String,
    from: String,
    to: String,
}

#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
struct YearDay {
    date: String,
    /// no-class, holiday, break or replacement.
    #[serde(rename = "type")]
    kind: String,
    /// The weekday whose classes meet, 1 = Monday.
    #[serde(skip_serializing_if = "Option::is_none")]
    replacement_day: Option<u8>,
    label: String,
    /// The person's own change to this day, as `save_calendar_exception` and
    /// `delete_calendar_exception` take it.
    #[serde(skip_serializing_if = "Option::is_none")]
    exception: Option<Exception>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
struct Exception {
    id: String,
    #[serde(rename(deserialize = "editVersion"))]
    version: String,
}

impl Tool for AcademicYear {
    const NAME: &'static str = "academic_year";
    const DESCRIPTION: &'static str = "An academic year's calendar with the person's changes applied: when each quarter starts and ends, holidays, breaks, days without classes, replacement days and the school's important dates.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[W::Calendar, W::Settings];
    type Args = YearArgs;
    type Output = YearAnswer;

    fn run(cx: &Context<'_>, YearArgs { year }: YearArgs) -> Result<YearAnswer, AgentError> {
        let (workspace, school) = cx.view()?;
        let WorkspaceQueryResult::AcademicYear(calendar) =
            schedule::query(&workspace, &school, WorkspaceQuery::AcademicYear { year })?
        else {
            return Err(unexpected());
        };
        pick(&json!(calendar))
    }
}
