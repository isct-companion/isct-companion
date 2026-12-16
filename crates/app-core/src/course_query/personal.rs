use super::{
    clash::{Timetable, WeeklySlot},
    Addition, FinderCatalog, FinderError, FinderRowView, IndexedCourse, Recommendation,
};
use crate::{
    schedule::{array, text_or_empty as text},
    study_profile::{CourseEligibility, CourseEligibilityStatus},
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub(crate) fn total_credits(course: &Value) -> f64 {
    ["lecture", "exercise", "lab"]
        .iter()
        .map(|key| {
            course
                .pointer(&format!("/credits/{key}"))
                .and_then(Value::as_f64)
                .unwrap_or(0.)
        })
        .sum()
}
/// The study guide's marks for the person's cohort and department
/// (`academicProfile.admissionYear`, `settings.departmentId`), by every code
/// they name: a row's printed `code`, its `codeAlias`, and every other code
/// of the subjects those belong to (`d/ty6xqz`). Matching is exact; a code
/// two rows name keeps the stronger mark.
pub(super) fn study_guide_marks(
    workspace: &Value,
    subjects: &super::SubjectIndex,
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
pub(crate) fn chosen_department(department: &str, chosen: &str) -> bool {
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
    crate::subscriptions::printed_codes(code)
        .into_iter()
        .find_map(|code| marks.get(code))
}

/// What a search reads from the workspace for one term and catalog,
/// whatever is typed: recommendations, the timetable, and each row's
/// eligibility and what adding it does.
pub(crate) struct FinderPersonal {
    pub(super) current_quarter: u8,
    pub(super) recommended: BTreeMap<String, Recommendation>,
    pub(super) busy: Vec<WeeklySlot>,
    eligibility: BTreeMap<String, CourseEligibility>,
    pub(super) ineligible: usize,
    /// Per catalog row: whether a default search lists it.
    pub(super) eligible: Vec<bool>,
    /// Catalog rows that clash, by id; every other row is free to add.
    additions: BTreeMap<String, Addition>,
    event_clashes: HashSet<String>,
    pub(super) placed_offerings: BTreeSet<String>,
}
impl FinderPersonal {
    pub(crate) fn new(
        workspace: &Value,
        catalog: &FinderCatalog,
        term: &str,
    ) -> Result<Self, FinderError> {
        let planned = crate::study_profile::PlannedTerm::new(workspace, term);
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
        let additions = courses()
            .map(|course| (text(course, "id"), timetable.addition(course)))
            .filter(|(_, addition)| *addition != Addition::Free)
            .map(|(id, addition)| (id.to_owned(), addition))
            .collect();
        let event_clashes = courses()
            .filter(|course| timetable.clashes_with_event(course))
            .map(|course| text(course, "id").to_owned())
            .collect();
        let placed_offerings = courses()
            .filter(|course| timetable.has(course))
            .map(|course| text(course, "id").to_owned())
            .collect();
        Ok(Self {
            current_quarter: text(workspace, "currentTerm")
                .chars()
                .rev()
                .nth(1)
                .and_then(|c| c.to_digit(10))
                .unwrap_or(1) as u8,
            recommended,
            busy: timetable.busy(),
            eligibility,
            ineligible,
            eligible,
            additions,
            event_clashes,
            placed_offerings,
        })
    }
    pub(super) fn ineligible(&self, id: &str) -> bool {
        self.eligibility
            .get(id)
            .is_some_and(|result| result.status == CourseEligibilityStatus::Ineligible)
    }
    /// One result as its row shows it.
    pub(super) fn row(&self, c: &IndexedCourse, matched: Vec<String>) -> FinderRowView {
        let id = text(&c.course, "id");
        let code = text(&c.course, "code");
        FinderRowView {
            course: c.course.clone(),
            matched,
            placed: self.placed_offerings.contains(id),
            addition: self.additions.get(id).cloned().unwrap_or(Addition::Free),
            event_clash: self.event_clashes.contains(id),
            credits: total_credits(&c.course),
            eligibility: self
                .eligibility
                .get(id)
                .filter(|result| result.status != CourseEligibilityStatus::Allowed)
                .cloned(),
            recommended: recommendation(&self.recommended, code).cloned(),
        }
    }
}
