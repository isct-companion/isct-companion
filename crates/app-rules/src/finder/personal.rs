use crate::error::RuleError;
use crate::finder::catalog::FinderCatalog;
use crate::finder::clash::{FinderClash, Timetable};
use crate::finder::contracts::{FinderLevels, FinderRowView, RowStanding};
use crate::finder::matching::IndexedCourse;
use crate::finder::subject_plan::{SubjectPlan, SubjectPlans};
use crate::finder::Recommendation;
use crate::schedule::credits::total_credits;
use crate::school::subjects::{printed_codes, SubjectIndex};
use crate::workspace::academic_profile::{admission_year, department_setting};
use crate::workspace::dates::Term;
use crate::workspace::records::{array, text_or_empty as text, visible};
use crate::workspace::study_profile::{CourseEligibility, CourseEligibilityStatus, PlannedTerm};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Arc,
};

pub(crate) fn weekly(course: &Value) -> impl Iterator<Item = &Value> {
    array(course, "schedule").iter().filter(|s| {
        text(s, "kind") == "weekly"
            && s.get("day").and_then(Value::as_u64).is_some_and(|v| v > 0)
            && array(s, "periods").len() == 2
    })
}
pub(crate) fn overlap(slot: &Value, from: u64, to: u64) -> bool {
    periods(slot).is_some_and(|(a, b)| a <= to && from <= b)
}
fn periods(slot: &Value) -> Option<(u64, u64)> {
    let at = |index: usize| array(slot, "periods").get(index)?.as_u64();
    Some((at(0)?, at(1)?))
}

/// Whether two offerings of one year meet at the same time.
pub(crate) fn meet_together(a: &Value, b: &Value) -> bool {
    let quarters = array(b, "quarters");
    array(a, "quarters").iter().any(|q| quarters.contains(q))
        && weekly(a).any(|a| {
            weekly(b).any(|b| {
                a["day"] == b["day"] && periods(b).is_some_and(|(from, to)| overlap(a, from, to))
            })
        })
}

/// The study guide's marks for the person's cohort and department
/// (`academicProfile.admissionYear`, `settings.departmentId`), by every code
/// they name: a row's printed `code`, its `codeAlias`, and every other code
/// of the subjects those belong to (`d/ty6xqz`). Matching is exact; a code
/// two rows name keeps the stronger mark.
pub(crate) fn study_guide_marks(
    workspace: &Value,
    subjects: &SubjectIndex,
    eligible: impl Fn(&str) -> bool,
) -> BTreeMap<String, Recommendation> {
    let mut marks: BTreeMap<String, Recommendation> = BTreeMap::new();
    let Some(department) = department_setting(workspace) else {
        return marks;
    };
    for row in study_guide_rows(workspace, Some(department)) {
        let code = text(row, "code");
        if code.is_empty() || !eligible(code) {
            continue;
        }
        let mark = Recommendation {
            group: text(row, "group").to_string(),
            mark: row
                .get("mark")
                .and_then(Value::as_str)
                .filter(|mark| !mark.is_empty())
                .map(str::to_string),
        };
        let printed =
            std::iter::once(code).chain(array(row, "codeAlias").iter().filter_map(Value::as_str));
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

/// The study guide's rows for the person's admission year, of one department
/// or of all.
pub(crate) fn study_guide_rows<'a>(
    workspace: &'a Value,
    department: Option<&'a str>,
) -> impl Iterator<Item = &'a Value> {
    let admission = admission_year(workspace);
    array(workspace, "recommendedCourses")
        .iter()
        .filter(move |row| {
            visible(row)
                && department
                    .is_none_or(|chosen| chosen_department(text(row, "departmentId"), chosen))
                && admission.is_none_or(|year| row["admissionYear"].as_i64() == Some(year.into()))
        })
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
/// whatever is typed: recommendations, the timetable, and each row's
/// eligibility and clashes.
pub struct FinderPersonal {
    /// The quarter of `term`, not today's.
    pub(crate) quarter: u8,
    pub(crate) recommended: BTreeMap<String, Recommendation>,
    /// Catalog rows a search for free slots leaves out: on the timetable
    /// already, or at the same time as a course there.
    pub(crate) taken: Arc<HashSet<String>>,
    eligibility: BTreeMap<String, CourseEligibility>,
    pub(crate) ineligible: usize,
    /// Per catalog row: whether a default search lists it.
    pub(crate) eligible: Vec<bool>,
    /// Only the rows that clash.
    clashes: BTreeMap<String, Vec<FinderClash>>,
    pub(crate) placed_offerings: BTreeSet<String>,
    /// Each subject on the person's record or plan for the year.
    plans: SubjectPlans,
    /// The rows of a subject passed, planned or awaiting its grade, with
    /// the quarters that say so.
    on_plan: HashMap<String, (RowStanding, Vec<String>)>,
    /// The course levels a search lists, a setting of this device.
    pub(crate) levels: FinderLevels,
}
impl FinderPersonal {
    pub fn new(workspace: &Value, catalog: &FinderCatalog, term: &str) -> Result<Self, RuleError> {
        let planned = PlannedTerm::new(workspace, term);
        let recommended = study_guide_marks(workspace, &catalog.subjects, |code| {
            planned.eligibility_of_code(Some(code)).status != CourseEligibilityStatus::Ineligible
        });
        let timetable = Timetable::new(workspace, term)?;
        let courses = || catalog.courses.iter().map(|c| &c.course);
        let eligibility = courses()
            .map(|course| (text(course, "id").to_string(), planned.eligibility(course)))
            .collect::<BTreeMap<_, _>>();
        let ineligible = eligibility
            .iter()
            .filter(|(_, result)| result.status == CourseEligibilityStatus::Ineligible)
            .map(|(id, _)| id.as_str())
            .collect::<HashSet<_>>();
        let eligible = courses()
            .map(|course| !ineligible.contains(text(course, "id")))
            .collect();
        let ineligible = ineligible.len();
        let clashes: BTreeMap<_, _> = courses()
            .map(|course| (text(course, "id").to_owned(), timetable.clashes(course)))
            .filter(|(_, clashes)| !clashes.is_empty())
            .collect();
        let placed_offerings: BTreeSet<_> = courses()
            .filter(|course| timetable.has(course))
            .map(|course| text(course, "id").to_owned())
            .collect();
        // A candidate is not chosen yet: the slot it holds is still free.
        let with_a_course = clashes
            .iter()
            .filter(|(_, clashes)| clashes.iter().any(chosen_course))
            .map(|(id, _)| id);
        let term = Term::parse(term)?;
        let plans = SubjectPlans::new(workspace, &catalog.subjects, term.year, None);
        let on_plan = catalog
            .courses
            .iter()
            // A wellness practical's class is a rule of its own: classes
            // count in pairs, so one passed, planned or awaiting its grade
            // leaves every other class open.
            .filter(|c| !c.one_class_of().is_empty())
            .filter_map(|c| {
                let plan = plans.of(c.subjects());
                let (standing, terms) = plan.standing()?;
                Some((text(&c.course, "id").to_owned(), (standing, terms.to_vec())))
            })
            .collect();
        let taken = with_a_course.chain(&placed_offerings).cloned().collect();
        Ok(Self {
            quarter: term.quarter,
            recommended,
            taken: Arc::new(taken),
            eligibility,
            ineligible,
            eligible,
            clashes,
            placed_offerings,
            plans,
            on_plan,
            levels: FinderLevels::stored(workspace),
        })
    }

    /// Where a catalog row stands for the plan (`RowStanding`). On the
    /// timetable as it is, it is placed though its subject is planned.
    pub(crate) fn standing(&self, c: &IndexedCourse) -> RowStanding {
        let id = text(&c.course, "id");
        let on_plan = self.on_plan.get(id).map(|(standing, _)| *standing);
        if self.ineligible(id) {
            RowStanding::Ineligible
        } else if on_plan == Some(RowStanding::Passed) {
            RowStanding::Passed
        } else if self.placed_offerings.contains(id) {
            RowStanding::Placed
        } else if let Some(standing) = on_plan {
            standing
        } else if self
            .clashes
            .get(id)
            .is_some_and(|clashes| clashes.iter().any(chosen_course))
        {
            RowStanding::Clash
        } else {
            RowStanding::Open
        }
    }
    pub(crate) fn ineligible(&self, id: &str) -> bool {
        self.eligibility
            .get(id)
            .is_some_and(|result| result.status == CourseEligibilityStatus::Ineligible)
    }
    /// Where the subjects one code names stand on the record and plan.
    pub(crate) fn plan_of<'a>(&self, subjects: impl IntoIterator<Item = &'a str>) -> SubjectPlan {
        self.plans.of(subjects)
    }
    /// The classes among `classes` the person may take, as rows.
    pub(crate) fn allowed_rows<'a>(
        &self,
        classes: impl IntoIterator<Item = &'a IndexedCourse>,
    ) -> Vec<FinderRowView> {
        classes
            .into_iter()
            .filter(|class| !self.ineligible(text(&class.course, "id")))
            .map(|class| self.row(class, Vec::new()))
            .collect()
    }
    /// One result as its row shows it.
    pub(crate) fn row(&self, c: &IndexedCourse, matched: Vec<String>) -> FinderRowView {
        let id = text(&c.course, "id");
        let code = text(&c.course, "code");
        let standing = self.standing(c);
        let terms = match (standing, self.on_plan.get(id)) {
            (RowStanding::Planned | RowStanding::Awaiting, Some((_, terms))) => terms.clone(),
            _ => Vec::new(),
        };
        FinderRowView {
            course: c.course.clone(),
            matched,
            placed: self.placed_offerings.contains(id),
            clashes: self.clashes.get(id).cloned().unwrap_or_default(),
            credits: total_credits(&c.course),
            eligibility: self
                .eligibility
                .get(id)
                .filter(|result| result.status != CourseEligibilityStatus::Allowed)
                .cloned(),
            recommended: recommendation(&self.recommended, code).cloned(),
            standing,
            terms,
            one_class_of: c.one_class_of().to_vec(),
        }
    }
}

/// A clash with a course the person chose: not an event of their own, and
/// not a candidate.
fn chosen_course(clash: &FinderClash) -> bool {
    clash.course_id.is_some() && !clash.candidate
}
