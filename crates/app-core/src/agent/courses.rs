//! Tools that find a course: the person's own, or the school's catalog.
use super::dto::{self, all};
use super::registry::{Effect, IdArgs, Tool};
use super::{non_empty, parse_term, AgentError, Context};
use app_rules::{
    finder::chosen_department,
    schedule::exams,
    views::{course_detail::course_detail, search::lecture_search},
    workspace::{
        changes::WorkspaceChange as W,
        contracts::{self, Material, RecommendedCourse},
        rows::{self, Stored},
    },
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(super) struct Course;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct CourseAnswer {
    course: dto::Course,
    lms_items: Vec<dto::LmsItem>,
    assignments: Vec<dto::Assignment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    syllabus_url: Option<String>,
    /// The dates set for an intensive course.
    #[serde(skip_serializing_if = "Option::is_none")]
    intensive: Option<dto::Intensive>,
}

impl Tool for Course {
    const NAME: &'static str = "course";
    const DESCRIPTION: &'static str =
        "One course with its LMS items, assignments and the link to its syllabus page.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[
        W::Courses,
        W::Registrations,
        W::Finder,
        W::Calendar,
        W::Materials,
        W::Assignments,
        W::Exams,
        W::Settings,
    ];
    type Args = IdArgs;
    type Output = CourseAnswer;

    fn run(cx: &Context<'_>, IdArgs { id }: IdArgs) -> Result<CourseAnswer, AgentError> {
        let id = non_empty(&id, "id")?;
        let (workspace, school) = cx.view()?;
        let course = rows::by_id(&workspace.courses, id).ok_or("course was not found")?;
        let detail = course_detail(&workspace, &school, id);

        let items = cx.store.listed::<Material>()?;
        let items = items.iter().filter(|item| item.course_id == id);
        let assignments = rows::visible(&workspace.assignments).filter(|row| row.course_id == id);
        let mut schedules = rows::visible(&workspace.intensive_schedules);
        Ok(CourseAnswer {
            course: course.into(),
            lms_items: all(items.filter(|item| item.visible != Some(false))),
            assignments: all(assignments.filter(|row| row.hidden != Some(true))),
            syllabus_url: detail.syllabus_url,
            intensive: schedules
                .find(|schedule| schedule.course_id == id)
                .map(dto::Intensive::from),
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

#[derive(Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
struct FoundCourse {
    id: String,
    term_id: String,
    code: String,
    title: String,
    instructor: String,
}

impl From<&contracts::Course> for FoundCourse {
    fn from(course: &contracts::Course) -> Self {
        Self {
            id: course.meta.id.clone(),
            term_id: course.term_id.clone(),
            code: course.code.clone(),
            title: course.title.clone(),
            instructor: course.instructor.clone(),
        }
    }
}

#[derive(Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
struct FoundAssignment {
    id: String,
    course_id: String,
    title: String,
    /// RFC 3339 with offset.
    #[serde(skip_serializing_if = "Option::is_none")]
    due_at: Option<String>,
}

impl From<&contracts::Assignment> for FoundAssignment {
    fn from(assignment: &contracts::Assignment) -> Self {
        Self {
            id: assignment.meta.id.clone(),
            course_id: assignment.course_id.clone(),
            title: assignment.title.clone(),
            due_at: assignment.due_at.clone(),
        }
    }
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
        let found = lecture_search(&workspace, &school, args.term.as_deref(), &query);
        let courses = rows::visible(&workspace.courses);
        let assignments = rows::visible(&workspace.assignments);
        Ok(SearchAnswer {
            courses: all(courses.filter(|row| found.course_ids.contains(&row.meta.id))),
            assignments: all(assignments.filter(|row| found.assignment_ids.contains(&row.meta.id))),
            exams: terms
                .iter()
                .flat_map(|term| exams::exam_views(&workspace, &school, term))
                .filter(|exam| found.exam_keys.contains(&exam.key))
                .map(dto::Exam::from)
                .collect(),
        })
    }
}

pub(super) struct SearchCatalog;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct QueryArgs {
    /// Words of a title, code or instructor; empty lists the catalog.
    query: String,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct CatalogAnswer {
    /// At most 100, best match first.
    offerings: Vec<dto::Offering>,
}

impl Tool for SearchCatalog {
    const NAME: &'static str = "search_catalog";
    const DESCRIPTION: &'static str =
        "Search the local bilingual course catalog (the public syllabus catalog Isct-Data publishes, as last read).";
    const EFFECT: Effect = Effect::Read;
    type Args = QueryArgs;
    type Output = CatalogAnswer;

    fn run(cx: &Context<'_>, QueryArgs { query }: QueryArgs) -> Result<CatalogAnswer, AgentError> {
        Ok(CatalogAnswer {
            offerings: all(&cx.store.catalog_search(&query)?),
        })
    }
}

pub(super) struct Recommended;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct RecommendedArgs {
    /// Defaults to the department chosen in Settings.
    #[serde(default)]
    department_id: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct RecommendedAnswer {
    courses: Vec<dto::RecommendedCourse>,
}

impl Tool for Recommended {
    const NAME: &'static str = "recommended";
    const DESCRIPTION: &'static str = "Recommended courses for the person's admission year. departmentId defaults to the department chosen in Settings.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[W::Finder, W::Settings];
    type Args = RecommendedArgs;
    type Output = RecommendedAnswer;

    fn run(cx: &Context<'_>, args: RecommendedArgs) -> Result<RecommendedAnswer, AgentError> {
        let (workspace, _) = cx.view()?;
        let chosen = workspace.settings.department_id.as_ref();
        let department = args.department_id.as_ref().or(chosen);
        let department =
            department.ok_or("departmentId is required: no department is chosen in Settings")?;
        let admission = workspace.academic_profile.admission_year;
        // No read model loads the list (`Fields::listed` in `workspace_changes`).
        let mut rows = cx.store.listed::<RecommendedCourse>()?;
        rows.retain(|row| {
            !row.is_deleted()
                && chosen_department(&row.department_id, department)
                && admission.is_none_or(|year| row.admission_year == year)
        });
        Ok(RecommendedAnswer { courses: all(&rows) })
    }
}
