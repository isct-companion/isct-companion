use super::{Addition, FinderCatalog, FinderError, FinderRowView, IndexedCourse, Recommendation};
use crate::{
    schedule::{array, clock_for_periods, text_or_empty as text, TeachingPeriod},
    study_profile::{CourseEligibility, CourseEligibilityStatus},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct BusySlot {
    pub day: u8,
    pub from: u8,
    pub to: u8,
}

pub(super) fn weekly(course: &Value) -> impl Iterator<Item = &Value> {
    array(course, "schedule").iter().filter(|s| {
        text(s, "kind") == "weekly"
            && s.get("day").and_then(Value::as_u64).is_some_and(|v| v > 0)
            && array(s, "periods").len() == 2
    })
}
pub(super) fn overlap(slot: &Value, from: u64, to: u64) -> bool {
    let p = array(slot, "periods");
    matches!((p.first().and_then(Value::as_u64),p.get(1).and_then(Value::as_u64)),(Some(a),Some(b)) if a<=to && from<=b)
}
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
pub(crate) fn clashes(course: &Value, busy: &[BusySlot]) -> bool {
    weekly(course).any(|s| {
        busy.iter().any(|b| {
            s.get("day").and_then(Value::as_u64) == Some(u64::from(b.day))
                && overlap(s, u64::from(b.from), u64::from(b.to))
        })
    })
}
pub(crate) fn same_offering(placed: &Value, offering: &Value) -> bool {
    match placed["offeringId"].as_str() {
        Some(id) => offering["id"] == id,
        None => !text(placed, "code").is_empty() && text(placed, "code") == text(offering, "code"),
    }
}

pub(super) fn clashing_courses<'a>(course: &Value, placed: &'a [Value]) -> Vec<&'a Value> {
    placed
        .iter()
        .filter(|p| {
            !same_offering(p, course)
                && array(p, "meetings").iter().any(|m| {
                    let periods: Vec<_> = array(m, "periods")
                        .iter()
                        .filter_map(Value::as_u64)
                        .collect();
                    match (periods.iter().min(), periods.iter().max()) {
                        (Some(from), Some(to)) => weekly(course).any(|s| {
                            array(m, "days").iter().any(|d| Some(d) == s.get("day"))
                                && overlap(s, *from, *to)
                        }),
                        _ => false,
                    }
                })
        })
        .collect()
}

/// Whether a catalog row's classes overlap one of these weekly events, which
/// have clock times instead of periods.
fn clashes_with_event(
    course: &Value,
    events: &[&Value],
    teaching_periods: &[TeachingPeriod],
) -> bool {
    weekly(course).any(|slot| {
        let periods = array(slot, "periods");
        let period = |index: usize| periods[index].as_u64().and_then(|p| u8::try_from(p).ok());
        let (Some(from), Some(to)) = (period(0), period(1)) else {
            return false;
        };
        let Ok((start, end)) = clock_for_periods(teaching_periods, [from, to]) else {
            return false;
        };
        events.iter().any(|event| {
            array(event, "days").contains(&slot["day"])
                && text(event, "startTime") < end
                && start < text(event, "endTime")
        })
    })
}

/// Whether two catalog rows share a weekly period.
pub(crate) fn offerings_clash(one: &Value, other: &Value) -> bool {
    weekly(one).any(|slot| {
        let periods = array(slot, "periods");
        match (periods[0].as_u64(), periods[1].as_u64()) {
            (Some(from), Some(to)) => {
                weekly(other).any(|s| s["day"] == slot["day"] && overlap(s, from, to))
            }
            _ => false,
        }
    })
}

/// What adding `course` to the `placed` courses does: the one rule behind the
/// finder's button, its clash count and what the add removes. It replaces only
/// when every course it clashes with is `replaceable`, so a replacement never
/// keeps a clash.
pub(crate) fn addition(
    course: &Value,
    placed: &[Value],
    replaceable: &HashSet<String>,
) -> Addition {
    let clashing = clashing_courses(course, placed);
    if clashing.is_empty() {
        Addition::Free
    } else if clashing
        .iter()
        .all(|placed| replaceable.contains(text(placed, "id")))
    {
        Addition::Replaces {
            courses: clashing
                .iter()
                .map(|placed| text(placed, "id").to_owned())
                .collect(),
        }
    } else {
        Addition::KeepsClash
    }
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

/// A replacement can free a timetable slot only if the draft is its sole
/// placement in this quarter. Finder previews and desktop writes use this list.
pub(crate) fn replaceable_drafts(
    placed: &[Value],
    plans: &[Value],
    memberships: &[Value],
    term: &str,
) -> HashSet<String> {
    let active_here = |row: &Value| crate::schedule::visible(row) && row["termId"] == term;
    let independent: HashSet<_> = memberships
        .iter()
        .filter(|row| active_here(row))
        .filter_map(|row| row["courseId"].as_str())
        .collect();
    let planned: HashSet<_> = plans
        .iter()
        .filter(|row| active_here(row))
        .filter_map(|row| row["offeringId"].as_str())
        .collect();
    placed
        .iter()
        .filter(|course| {
            course["offeringId"]
                .as_str()
                .is_some_and(|id| planned.contains(id))
                && !independent.contains(text(course, "id"))
        })
        .map(|course| text(course, "id").to_owned())
        .collect()
}

/// What a search reads from the workspace for one term and catalog,
/// whatever is typed: recommendations, the timetable, and each row's
/// eligibility and what adding it does.
pub(crate) struct FinderPersonal {
    pub(super) current_quarter: u8,
    pub(super) recommended: BTreeMap<String, Recommendation>,
    pub(super) busy: Vec<BusySlot>,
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
        let placed = crate::schedule::scheduled_courses(workspace, term);
        let busy: Vec<BusySlot> = placed
            .iter()
            .flat_map(|c| array(c, "meetings"))
            .flat_map(|m| {
                let periods: Vec<_> = array(m, "periods")
                    .iter()
                    .filter_map(Value::as_u64)
                    .collect();
                let (from, to) = match (periods.iter().min(), periods.iter().max()) {
                    (Some(a), Some(b)) => (*a as u8, *b as u8),
                    _ => return Vec::new(),
                };
                array(m, "days")
                    .iter()
                    .filter_map(|d| {
                        d.as_u64().map(|day| BusySlot {
                            day: day as u8,
                            from,
                            to,
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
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
        let replaceable = replaceable_drafts(
            &placed,
            array(workspace, "planItems"),
            array(workspace, "memberships"),
            term,
        );
        let additions = courses()
            .map(|c| (text(c, "id"), addition(c, &placed, &replaceable)))
            .filter(|(_, addition)| *addition != Addition::Free)
            .map(|(id, addition)| (id.to_owned(), addition))
            .collect();
        let teaching_periods = crate::schedule::teaching_periods(workspace)?;
        let events: Vec<_> = array(workspace, "events")
            .iter()
            .filter(|row| crate::schedule::visible(row) && row["termId"] == term)
            .collect();
        let event_clashes = courses()
            .filter(|c| clashes_with_event(c, &events, &teaching_periods))
            .map(|c| text(c, "id").to_owned())
            .collect();
        let placed_offerings = courses()
            .filter(|course| placed.iter().any(|row| same_offering(row, course)))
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
            busy,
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
