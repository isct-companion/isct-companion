//! A department's required courses as a year's plan: which are passed or
//! planned already, and for the rest the class that clashes least.
use crate::error::RuleError;
use crate::finder::catalog::{FinderCatalog, FinderDepartment};
use crate::finder::contracts::FinderRowView;
use crate::finder::first_year::{self, FirstYear};
use crate::finder::personal::{
    chosen_department, meet_together, study_guide_rows, weekly, FinderPersonal,
};
use crate::finder::year_plan::trials;
use crate::schedule::course_scope::PlanState;
use crate::schedule::credits::total_credits;
use crate::schedule::plan_rows::{first_quarter, offering_quarters, plan_rows};
use crate::school::departments::SyllabusDepartment;
use crate::text::locale::pick;
use crate::workspace::academic_profile::{admission_year, department_setting};
use crate::workspace::changes::WorkspaceChange;
use crate::workspace::dates::Term;
use crate::workspace::records::{array, text_or_empty as text, visible};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RequiredCoursesRequest {
    /// The quarter on screen; its academic year is planned.
    pub term: String,
    /// The department, or "first-year" for the first year's courses; the
    /// person's own when absent, and the first year's in their first year.
    #[serde(default)]
    pub department: Option<String>,
    /// 200 for second-year courses, 300 for third-year ones; the year of
    /// study the planned year is when absent.
    #[serde(default)]
    pub level: Option<u16>,
}

/// The study guide's courses of one department and level: the required ones,
/// and the rest of its table, which the person chooses among.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RequiredCourses {
    /// The departments the person's admission year has a study guide for,
    /// after the first year's courses when it has those.
    pub departments: Vec<FinderDepartment>,
    pub department: Option<String>,
    pub levels: Vec<u16>,
    pub level: Option<u16>,
    pub courses: Vec<RequiredCourse>,
    /// The first year's 文系教養 groups, one course of each to take. A group
    /// one of whose courses is passed or planned lists that alone.
    pub groups: Vec<RequiredGroup>,
    /// The table's other courses (選択科目). The guide asks for a number of
    /// credits from the whole table, not for each of them, and states it only
    /// in its PDF.
    pub electives: Vec<RequiredCourse>,
    /// The credits of `electives` passed, and planned from now on or awaiting
    /// their grade.
    pub elective_passed: f64,
    pub elective_planned: f64,
    /// The department's study guide, which states how many credits it asks
    /// for, or the first year's.
    pub guide: Option<String>,
    /// Whose study guide the first year's list follows, while it is shown.
    pub first_year: Option<FirstYearGuide>,
    /// The year whose syllabus each quarter is read from (`catalog_years`).
    pub catalog_years: [u16; 4],
    pub reads: Vec<WorkspaceChange>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RequiredCourse {
    pub code: String,
    pub title: String,
    pub status: RequiredStatus,
    /// The quarters it is planned or taken in already.
    pub terms: Vec<String>,
    /// Its classes in the catalog the year is planned from.
    pub classes: Vec<FinderRowView>,
    /// The class that clashes least of those still to come with a weekly
    /// time, or the first of the rest for the person to take by hand. Of the
    /// first year's courses only one of a single class is picked.
    pub picked: Option<String>,
    /// Added unless the person says otherwise, and by "Select all": `picked`
    /// is still to come and has a weekly time. Every elective is theirs to
    /// choose.
    pub suggested: bool,
    /// Why a class of `classes` is not picked for the person, by its id.
    pub unready: BTreeMap<String, Unready>,
    /// The guide recommends it (○).
    pub recommended: bool,
    pub credits: f64,
    /// A trial draft of it that its quarter's own syllabus disagrees with:
    /// its course id, to change it to one of `classes`.
    pub trial: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct FirstYearGuide {
    /// The admission year of the guide, or the person's when there is none.
    pub year: i32,
    pub basis: GuideBasis,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum GuideBasis {
    /// The person's admission year's.
    Own,
    /// The latest one, their admission year being unknown.
    Reference,
    /// None: the list has no first year's courses for their admission year.
    Missing,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RequiredGroup {
    pub kind: LiberalArtsGroup,
    pub courses: Vec<RequiredCourse>,
}

/// The kinds of 文系教養 the first year takes one 100-level course of each.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum LiberalArtsGroup {
    Humanities,
    SocialSciences,
    Interdisciplinary,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum Unready {
    /// It has no weekly time, as a thesis or a seminar often has not.
    Untimed,
    /// It meets in a quarter begun already.
    Begun,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum RequiredStatus {
    Open,
    Passed,
    Planned,
    /// Registered in a quarter that is over, with no grade for it yet: taken,
    /// not open again. Failed there, it is open again.
    Awaiting,
    /// A candidate or a class sat in on holds it from now on: it plans no
    /// credit, but the person has it in mind and keeps its state.
    Held,
    /// The person may not take it in this year.
    Ineligible,
    /// The catalog has no such course.
    NotOffered,
    /// Planned from an earlier year's syllabus, and its quarter's own differs:
    /// the person changes its class (`RequiredCourse::trial`).
    NeedsChange,
}

pub fn required_courses(
    workspace: &Value,
    catalog: &FinderCatalog,
    personal: &FinderPersonal,
    request: &RequiredCoursesRequest,
) -> Result<RequiredCourses, RuleError> {
    let year = Term::parse(&request.term)?.year;
    let admission = admission_year(workspace);
    let selection = select_guide(workspace, catalog, request, year, admission);
    let (mut required, mut electives, grouped) = partition_guide(selection.rows);
    let (levels, level) =
        select_level(&mut required, &mut electives, request.level, selection.studied);

    let trials = trials(workspace, &plan_rows(workspace), catalog, year);
    let builder = CourseBuilder {
        workspace,
        catalog,
        personal,
        trials: &trials,
        year,
    };
    let language = catalog.language.code();

    let mut courses: Vec<_> = required
        .into_iter()
        .map(|(code, row)| builder.build(code, row))
        .collect();
    if selection.first_year {
        pick_first_year(&mut courses);
    } else {
        pick_required(&mut courses, language);
    }

    let groups = grouped
        .into_iter()
        .map(|(kind, rows)| {
            let mut courses: Vec<_> = rows
                .into_iter()
                .map(|row| builder.build(text(row, "code"), row))
                .collect();
            // A course passed, planned or awaiting its grade meets its group.
            // One to change does not: the person may take another of the group
            // in its place.
            if courses.iter().any(meets_group) {
                courses.retain(meets_group);
            }
            pick_first_year(&mut courses);
            RequiredGroup { kind, courses }
        })
        .collect();

    let mut electives: Vec<_> = electives
        .into_iter()
        .map(|(code, row)| builder.build(code, row))
        .collect();
    pick_electives(&mut electives, language);

    let elective_passed = credits_in(&electives, &[RequiredStatus::Passed]);
    let elective_planned =
        credits_in(&electives, &[RequiredStatus::Planned, RequiredStatus::Awaiting]);
    let guide = guide_pdf(workspace, admission, selection.department.as_deref(), selection.table);
    let first_year_guide = first_year_guide(selection.first_year, selection.table, admission);

    Ok(RequiredCourses {
        departments: selection.departments,
        department: selection.department,
        levels: levels.into_iter().collect(),
        level,
        courses,
        groups,
        elective_passed,
        elective_planned,
        electives,
        guide,
        first_year: first_year_guide,
        catalog_years: catalog.years,
        reads: crate::finder::FINDER_READS.to_vec(),
        seq: 0,
    })
}

struct GuideSelection<'a> {
    departments: Vec<FinderDepartment>,
    department: Option<String>,
    first_year: bool,
    table: Option<&'a FirstYear>,
    studied: Option<u16>,
    rows: Vec<&'a Value>,
}

fn select_guide<'a>(
    workspace: &'a Value,
    catalog: &FinderCatalog,
    request: &RequiredCoursesRequest,
    year: i32,
    admission: Option<i32>,
) -> GuideSelection<'a> {
    let rows: Vec<_> = study_guide_rows(workspace, None).collect();
    let guides: BTreeSet<_> = rows.iter().map(|row| text(row, "departmentId")).collect();
    let table = FirstYear::of(admission);
    let departments: Vec<_> = std::iter::once(first_year::department(catalog.language))
        .chain(
            SyllabusDepartment::all()
                .iter()
                .filter(|department| guides.contains(department.id.as_str()))
                .map(|department| FinderDepartment::shown(department, catalog.language)),
        )
        .collect();
    let studied = admission
        .and_then(|admitted| u16::try_from(year - admitted + 1).ok())
        .map(|studied| studied.saturating_mul(100));
    let department = request
        .department
        .as_deref()
        .or_else(|| (table.is_some() && studied == Some(100)).then_some(first_year::ID))
        .or(department_setting(workspace))
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let first_year = department.as_deref() == Some(first_year::ID);
    let table = table.filter(|_| first_year);
    // The first year's table reads as a department's rows do.
    let guide: Vec<&Value> = match (table, &department) {
        (Some(table), _) => table.rows.iter().collect(),
        (None, Some(department)) => rows
            .iter()
            .copied()
            .filter(|row| chosen_department(text(row, "departmentId"), department))
            .collect(),
        (None, None) => Vec::new(),
    };
    GuideSelection {
        departments,
        department,
        first_year,
        table,
        studied,
        rows: guide,
    }
}

type GuideGroups<'a> = (
    BTreeMap<&'a str, &'a Value>,
    BTreeMap<&'a str, &'a Value>,
    Vec<(LiberalArtsGroup, Vec<&'a Value>)>,
);

/// One subject once, though the guide may list it in two groups; a subject
/// required in one is required. A 文系教養 course is one of its group's.
fn partition_guide<'a>(guide: Vec<&'a Value>) -> GuideGroups<'a> {
    let mut required = BTreeMap::new();
    let mut electives = BTreeMap::new();
    let mut grouped = Vec::<(LiberalArtsGroup, Vec<&'a Value>)>::new();
    for row in guide {
        if let Ok(kind) = LiberalArtsGroup::deserialize(&row["liberalArts"]) {
            match grouped.iter_mut().find(|(group, _)| *group == kind) {
                Some((_, rows)) => rows.push(row),
                None => grouped.push((kind, vec![row])),
            }
        } else if text(row, "mark") == "required" {
            required.insert(text(row, "code"), row);
        } else {
            electives.insert(text(row, "code"), row);
        }
    }
    electives.retain(|code, _| !required.contains_key(code));
    (required, electives, grouped)
}

/// A department's guide is planned the second year on, one level at a time;
/// one with no such level, as the first year's, is listed whole.
fn select_level(
    required: &mut BTreeMap<&str, &Value>,
    electives: &mut BTreeMap<&str, &Value>,
    requested: Option<u16>,
    studied: Option<u16>,
) -> (BTreeSet<u16>, Option<u16>) {
    let level_of = |row: &Value| row["level"].as_u64().and_then(|n| u16::try_from(n).ok());
    let levels: BTreeSet<_> = required
        .values()
        .chain(electives.values())
        .filter_map(|row| level_of(row))
        .filter(|level| *level >= 200)
        .collect();
    let level = requested
        .or(studied)
        .filter(|level| levels.contains(level))
        .or_else(|| levels.first().copied());
    let at_level = |row: &&Value| level.is_none_or(|level| level_of(row) == Some(level));
    required.retain(|_, row| at_level(row));
    electives.retain(|_, row| at_level(row));
    (levels, level)
}

struct CourseBuilder<'a> {
    workspace: &'a Value,
    catalog: &'a FinderCatalog,
    personal: &'a FinderPersonal,
    trials: &'a BTreeMap<String, crate::finder::year_plan::TrialDraft>,
    year: i32,
}

impl CourseBuilder<'_> {
    /// A class is picked for the person only while it is still to come and
    /// meets weekly; a quarter begun is past registering (`PlanState::new_in`).
    fn unready(&self, row: &FinderRowView) -> Option<Unready> {
        let begun = first_quarter(&row.course).is_some_and(|quarter| {
            PlanState::new_in(self.workspace, &format!("{}-{quarter}Q", self.year))
                == PlanState::Attending
        });
        if begun {
            Some(Unready::Begun)
        } else if weekly(&row.course).next().is_none() {
            Some(Unready::Untimed)
        } else {
            None
        }
    }

    fn build(&self, code: &str, row: &Value) -> RequiredCourse {
        let plan = self.personal.plan_of(self.catalog.subjects_of(code));
        let classes = self.catalog.classes(code);
        let allowed = self.personal.allowed_rows(classes.iter().copied());
        let trial = plan
            .courses
            .iter()
            .find(|id| {
                self.trials
                    .get(id.as_str())
                    .is_some_and(|trial| trial.check.needs_change())
            })
            .cloned();
        let status = if plan.passed {
            RequiredStatus::Passed
        } else if trial.is_some() {
            RequiredStatus::NeedsChange
        } else if !plan.planned.is_empty() {
            RequiredStatus::Planned
        } else if !plan.awaiting.is_empty() {
            RequiredStatus::Awaiting
        } else if plan.held {
            RequiredStatus::Held
        } else if classes.is_empty() {
            RequiredStatus::NotOffered
        } else if allowed.is_empty() {
            RequiredStatus::Ineligible
        } else {
            RequiredStatus::Open
        };
        let title = classes.first().map_or_else(
            || pick(row.get("title"), self.catalog.language).unwrap_or_default(),
            |class| text(&class.course, "title"),
        );
        // The classes ready to pick come first; the rest stay to take by hand.
        let mut classes: Vec<_> = allowed
            .into_iter()
            .map(|row| (self.unready(&row), row))
            .collect();
        classes.sort_by_key(|(unready, _)| unready.is_some());
        let unready = classes
            .iter()
            .filter_map(|(unready, row)| Some((row_id(row), (*unready)?)))
            .collect();
        let classes: Vec<_> = classes.into_iter().map(|(_, row)| row).collect();
        RequiredCourse {
            code: code.to_owned(),
            title: title.to_owned(),
            status,
            terms: if status == RequiredStatus::Awaiting {
                plan.awaiting
            } else {
                plan.planned
            },
            // A trial to change takes its first class unless the person
            // picks another.
            picked: (status == RequiredStatus::NeedsChange)
                .then(|| classes.first().map(row_id))
                .flatten(),
            classes,
            suggested: false,
            unready,
            recommended: text(row, "mark") == "recommended",
            credits: total_credits(row),
            trial,
        }
    }
}

fn row_id(row: &FinderRowView) -> String {
    text(&row.course, "id").to_owned()
}

fn meets_group(course: &RequiredCourse) -> bool {
    matches!(
        course.status,
        RequiredStatus::Passed | RequiredStatus::Planned | RequiredStatus::Awaiting
    )
}

/// A first-year course has a class for each group of students, which the
/// person picks: only a course of one class comes picked, and they are listed
/// by quarter.
fn pick_first_year(courses: &mut [RequiredCourse]) {
    for course in courses.iter_mut() {
        if let [class] = &course.classes[..] {
            course.picked = Some(row_id(class));
        }
    }
    courses.sort_by_cached_key(|course| {
        course
            .classes
            .iter()
            .map(|row| offering_quarters(&row.course))
            .min()
    });
}

fn pick_required(courses: &mut [RequiredCourse], language: &str) {
    let open: Vec<_> = courses
        .iter()
        .enumerate()
        .filter(|(_, course)| course.status == RequiredStatus::Open)
        .map(|(index, course)| (index, ready(course)))
        .collect();
    for (index, class) in least_clashing(&open, language) {
        let course = &mut courses[index];
        course.picked = Some(row_id(&course.classes[class]));
        course.suggested = true;
    }
    // With no class to come at a weekly time, the first waits for the
    // person's tick; `unready` says why.
    for course in courses
        .iter_mut()
        .filter(|course| course.status == RequiredStatus::Open && course.picked.is_none())
    {
        course.picked = course.classes.first().map(row_id);
    }
}

/// An elective is weighed against the timetable alone: the person takes some
/// of them, not all.
fn pick_electives(electives: &mut [RequiredCourse], language: &str) {
    for course in electives
        .iter_mut()
        .filter(|course| course.status == RequiredStatus::Open)
    {
        let picked = least_clashing(&[(0, ready(course))], language)
            .first()
            .map(|(_, class)| row_id(&course.classes[*class]))
            .or_else(|| course.classes.first().map(row_id));
        course.picked = picked;
    }
}

fn credits_in(electives: &[RequiredCourse], statuses: &[RequiredStatus]) -> f64 {
    electives
        .iter()
        .filter(|course| statuses.contains(&course.status))
        .map(|course| course.credits)
        .sum()
}

fn guide_pdf(
    workspace: &Value,
    admission: Option<i32>,
    department: Option<&str>,
    table: Option<&FirstYear>,
) -> Option<String> {
    let guide = department.and_then(|department| {
        array(workspace, "departments")
            .iter()
            .filter(|row| visible(row))
            .filter(|row| {
                admission.is_none_or(|year| row["admissionYear"].as_i64() == Some(year.into()))
            })
            .find(|row| {
                text(row, "id")
                    .rsplit(':')
                    .next()
                    .is_some_and(|id| chosen_department(id, department))
            })
            .map(|row| text(row, "guidePdf"))
            .filter(|url| !url.is_empty())
            .map(str::to_owned)
    });
    guide.or_else(|| Some(table?.source.first()?.url.clone()))
}

fn first_year_guide(
    first_year: bool,
    table: Option<&FirstYear>,
    admission: Option<i32>,
) -> Option<FirstYearGuide> {
    match (table, admission) {
        _ if !first_year => None,
        (Some(table), admitted) => Some(FirstYearGuide {
            year: table.admission_year,
            basis: if admitted.is_some() {
                GuideBasis::Own
            } else {
                GuideBasis::Reference
            },
        }),
        (None, Some(year)) => Some(FirstYearGuide { year, basis: GuideBasis::Missing }),
        (None, None) => None,
    }
}

/// The classes of `course` ready to pick, which come first.
fn ready(course: &RequiredCourse) -> &[FinderRowView] {
    let count = course
        .classes
        .iter()
        .take_while(|row| !course.unready.contains_key(text(&row.course, "id")))
        .count();
    &course.classes[..count]
}

/// One class of each course: the one that meets the fewest courses, on the
/// timetable or picked here, then one taught in the content language. Each
/// pick is judged again against the others for three rounds.
fn least_clashing(open: &[(usize, &[FinderRowView])], language: &str) -> Vec<(usize, usize)> {
    let mut picks: Vec<Option<usize>> = vec![None; open.len()];
    // Three rounds bound the work; they do not promise the fewest clashes.
    // Four courses of two slots each can still lose a clash in a fourth
    // round. The clashes left stay marked on the plan, where the person
    // changes a class by hand.
    for _ in 0..3 {
        for course in 0..open.len() {
            let rows = open[course].1;
            let score = |class: usize| {
                let offering = &rows[class].course;
                let placed = rows[class].clashes.iter().filter(|c| c.course_id.is_some());
                let picked = picks.iter().enumerate().filter(|(other, pick)| {
                    *other != course
                        && pick.is_some_and(|pick| {
                            meet_together(offering, &open[*other].1[pick].course)
                        })
                });
                let foreign = text(offering, "instructionLanguage") != language;
                (placed.count() + picked.count(), foreign)
            };
            let best = (0..rows.len()).min_by_key(|class| score(*class));
            picks[course] = best;
        }
    }
    open.iter()
        .zip(picks)
        .filter_map(|((index, ..), pick)| Some((*index, pick?)))
        .collect()
}
