//! What one person and term add to the catalog: the guide's marks, the
//! timetable, and what each row may not or need not be added for.
use crate::error::RuleError;
use crate::finder::catalog::FinderCatalog;
use crate::finder::clash::{FinderClash, Timetable};
use crate::finder::contracts::FinderRowView;
use crate::finder::matching::IndexedCourse;
use crate::finder::Recommendation;
use crate::merge::catalog::catalog_plan_terms;
use crate::school::subjects::{printed_codes, SubjectIndex};
use crate::workspace::contracts::{Offering, ScheduleEntry, Workspace};
use crate::workspace::rows;
use crate::workspace::study_profile::{CourseEligibility, CourseEligibilityStatus, PlannedTerm};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::Arc,
};

/// The weekday and the periods of each weekly slot.
pub(crate) fn weekly(offering: &Offering) -> impl Iterator<Item = (u8, (u8, u8))> + '_ {
    offering.schedule.iter().filter_map(|entry| match entry {
        ScheduleEntry::Weekly { day, periods, .. } if *day > 0 => Some((*day, *periods)),
        _ => None,
    })
}

/// The study guide's marks for the person's cohort and department
/// (`academicProfile.admissionYear`, `settings.departmentId`), by every code
/// they name: a row's printed `code`, its `codeAlias`, and every other code
/// of the subjects those belong to (`d/ty6xqz`). Matching is exact; a code
/// two rows name keeps the stronger mark.
pub(crate) fn study_guide_marks(
    workspace: &Workspace,
    subjects: &SubjectIndex,
    eligible: impl Fn(&str) -> bool,
) -> BTreeMap<String, Recommendation> {
    let mut marks: BTreeMap<String, Recommendation> = BTreeMap::new();
    let department = workspace.settings.department_id.as_deref();
    let Some(department) = department.filter(|id| !id.is_empty()) else {
        return marks;
    };
    let admission = workspace.academic_profile.admission_year;
    let listed = rows::visible(&workspace.recommended_courses)
        .filter(|row| chosen_department(&row.department_id, department))
        .filter(|row| admission.is_none_or(|year| row.admission_year == year))
        .map(|row| &row.course);
    for course in listed {
        let code = course.code.as_str();
        if code.is_empty() || !eligible(code) {
            continue;
        }
        let mark = Recommendation {
            group: course.group.clone(),
            mark: course.mark.clone().filter(|mark| !mark.is_empty()),
        };
        let aliases = course.code_alias.iter().flatten().map(String::as_str);
        let printed = std::iter::once(code).chain(aliases);
        for named in printed.flat_map(|code| subjects.same_subject(code)) {
            let stronger = marks
                .get(named)
                .is_none_or(|kept| mark_strength(Some(&mark)) > mark_strength(Some(kept)));
            if stronger {
                marks.insert(named.to_string(), mark.clone());
            }
        }
    }
    marks
}

/// Whether a study-guide row of `department` is the chosen department's;
/// Settings may hold a scoped id such as "school:ee".
pub fn chosen_department(department: &str, chosen: &str) -> bool {
    !department.is_empty() && (department == chosen || chosen.ends_with(&format!(":{department}")))
}

/// How strongly a mark recommends: required, then recommended, then none.
pub(crate) fn mark_strength(mark: Option<&Recommendation>) -> u8 {
    match mark.and_then(|mark| mark.mark.as_deref()) {
        Some("required") => 2,
        Some("") | None => 0,
        Some(_) => 1,
    }
}

/// The mark of an offering's printed code: the code itself, or either code
/// of one the syllabus prints as `ENT.A635(LAC.A635)`.
pub(crate) fn recommendation<'a>(
    marks: &'a BTreeMap<String, Recommendation>,
    code: &str,
) -> Option<&'a Recommendation> {
    printed_codes(code)
        .into_iter()
        .find_map(|code| marks.get(code))
}

/// What a search reads from the workspace for one term and catalog,
/// whatever is typed: the courses taught in that term, recommendations, the
/// timetable, and each row's eligibility and clashes.
pub struct FinderPersonal {
    /// The catalog's courses taught in the term, the only ones it can plan.
    /// Kept here so that typing never reads the other quarters' rows.
    pub(crate) taught: Vec<Arc<IndexedCourse>>,
    pub(crate) recommended: BTreeMap<String, Recommendation>,
    /// Catalog rows a search for free slots leaves out: on the timetable
    /// already, or at the same time as a course there.
    pub(crate) taken: Arc<HashSet<String>>,
    eligibility: BTreeMap<String, CourseEligibility>,
    pub(crate) ineligible: usize,
    /// Per taught course: whether a default search lists it.
    eligible: Vec<bool>,
    /// Only the rows that clash.
    clashes: BTreeMap<String, Vec<FinderClash>>,
    pub(crate) placed_offerings: BTreeSet<String>,
}

impl FinderPersonal {
    pub fn new(
        workspace: &Workspace,
        catalog: &FinderCatalog,
        term: &str,
    ) -> Result<Self, RuleError> {
        let planned = PlannedTerm::new(workspace, term);
        let recommended = study_guide_marks(workspace, &catalog.subjects, |code| {
            planned.eligibility_of_code(code).status != CourseEligibilityStatus::Ineligible
        });
        let timetable = Timetable::new(workspace, term)?;
        let taught: Vec<_> = catalog
            .courses
            .iter()
            .filter(|c| catalog_plan_terms(&c.offering).iter().any(|t| t == term))
            .cloned()
            .collect();
        let courses = || taught.iter().map(|c| &c.offering);
        let eligibility = courses()
            .map(|course| (course.meta.id.clone(), planned.eligibility(course)))
            .collect::<BTreeMap<_, _>>();
        let ineligible = eligibility
            .iter()
            .filter(|(_, result)| result.status == CourseEligibilityStatus::Ineligible)
            .map(|(id, _)| id.as_str())
            .collect::<HashSet<_>>();
        let eligible = courses()
            .map(|course| !ineligible.contains(course.meta.id.as_str()))
            .collect();
        let ineligible = ineligible.len();
        let clashes: BTreeMap<_, _> = courses()
            .map(|course| (course.meta.id.clone(), timetable.clashes(course)))
            .filter(|(_, clashes)| !clashes.is_empty())
            .collect();
        let placed_offerings: BTreeSet<_> = courses()
            .filter(|course| timetable.has(course))
            .map(|course| course.meta.id.clone())
            .collect();
        let with_a_course = clashes
            .iter()
            .filter(|(_, clashes)| clashes.iter().any(|clash| clash.course_id.is_some()))
            .map(|(id, _)| id);
        let taken = with_a_course.chain(&placed_offerings).cloned().collect();
        Ok(Self {
            recommended,
            taken: Arc::new(taken),
            eligibility,
            ineligible,
            eligible,
            clashes,
            placed_offerings,
            taught,
        })
    }

    /// The courses a search may list.
    pub(crate) fn listed(&self, include_ineligible: bool) -> Vec<&IndexedCourse> {
        let courses = self.taught.iter().zip(&self.eligible);
        courses
            .filter(|(_, eligible)| include_ineligible || **eligible)
            .map(|(course, _)| course.as_ref())
            .collect()
    }

    pub(crate) fn ineligible(&self, id: &str) -> bool {
        self.eligibility
            .get(id)
            .is_some_and(|result| result.status == CourseEligibilityStatus::Ineligible)
    }

    /// One result as its row shows it.
    pub(crate) fn row(&self, c: &IndexedCourse, matched: Vec<String>) -> FinderRowView {
        let Offering { meta, code, credits, .. } = &c.offering;
        let id = &meta.id;
        FinderRowView {
            course: c.shown.clone(),
            matched,
            placed: self.placed_offerings.contains(id),
            clashes: self.clashes.get(id).cloned().unwrap_or_default(),
            credits: credits.total(),
            eligibility: self
                .eligibility
                .get(id)
                .filter(|result| result.status != CourseEligibilityStatus::Allowed)
                .cloned(),
            recommended: recommendation(&self.recommended, code).cloned(),
        }
    }
}
