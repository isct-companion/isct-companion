use crate::error::RuleError;
use crate::finder::catalog::FinderCatalog;
use crate::finder::clash::{FinderClash, Timetable};
use crate::finder::contracts::FinderRowView;
use crate::finder::matching::IndexedCourse;
use crate::finder::Recommendation;
use crate::merge::catalog::catalog_plan_terms;
use crate::schedule::credits::total_credits;
use crate::school::subjects::{printed_codes, SubjectIndex};
use crate::workspace::records::{array, text_or_empty as text};
use crate::workspace::study_profile::{CourseEligibility, CourseEligibilityStatus, PlannedTerm};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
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
    let p = array(slot, "periods");
    matches!((p.first().and_then(Value::as_u64),p.get(1).and_then(Value::as_u64)),(Some(a),Some(b)) if a<=to && from<=b)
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
    let Some(department) = workspace
        .pointer("/settings/departmentId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    else {
        return marks;
    };
    let admission = workspace
        .pointer("/academicProfile/admissionYear")
        .and_then(Value::as_i64);
    for row in array(workspace, "recommendedCourses") {
        if row.get("deletedAt").is_some_and(|at| !at.is_null())
            || row.get("missingSince").is_some_and(|at| !at.is_null())
            || !chosen_department(text(row, "departmentId"), department)
            || admission.is_some_and(|year| row["admissionYear"].as_i64() != Some(year))
        {
            continue;
        }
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
    pub(crate) eligible: Vec<bool>,
    /// Only the rows that clash.
    clashes: BTreeMap<String, Vec<FinderClash>>,
    pub(crate) placed_offerings: BTreeSet<String>,
}
impl FinderPersonal {
    pub fn new(workspace: &Value, catalog: &FinderCatalog, term: &str) -> Result<Self, RuleError> {
        let planned = PlannedTerm::new(workspace, term);
        let recommended = study_guide_marks(workspace, &catalog.subjects, |code| {
            planned.eligibility_of_code(Some(code)).status != CourseEligibilityStatus::Ineligible
        });
        let timetable = Timetable::new(workspace, term)?;
        let taught: Vec<_> = catalog
            .courses
            .iter()
            .filter(|c| catalog_plan_terms(&c.course).iter().any(|t| t == term))
            .cloned()
            .collect();
        let courses = || taught.iter().map(|c| &c.course);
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
    pub(crate) fn ineligible(&self, id: &str) -> bool {
        self.eligibility
            .get(id)
            .is_some_and(|result| result.status == CourseEligibilityStatus::Ineligible)
    }
    /// One result as its row shows it.
    pub(crate) fn row(&self, c: &IndexedCourse, matched: Vec<String>) -> FinderRowView {
        let id = text(&c.course, "id");
        let code = text(&c.course, "code");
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
            reviews: Vec::new(),
        }
    }
}
