//! Where each subject stands on the person's record and plan, for the year
//! planned: passed, planned, awaiting its grade, or held by a candidate. Every
//! search and the required list read it from here, so a course stands alike
//! in both, and an add is held to it (`add_refusal`).
use crate::error::RuleError;
use crate::finder::contracts::RowStanding;
use crate::schedule::course_scope::{course_ids_by_term, enrolled_courses, plan_states, PlanState};
use crate::schedule::grades::{grade_terms, passed};
use crate::schedule::plan_rows::{plan_rows, PlanRows};
use crate::school::subjects::SubjectIndex;
use crate::workspace::dates::Term;
use crate::workspace::records::{array, text_or_empty as text, visible};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// One subject, or the subjects of one code merged (`SubjectPlans::of`).
#[derive(Clone, Debug, Default)]
pub(crate) struct SubjectPlan {
    pub(crate) passed: bool,
    /// The quarters it is planned in from the planned year on, or from today
    /// when that is earlier: registered there, or a chosen draft. What is
    /// over does not count as planned.
    pub(crate) planned: Vec<String>,
    /// The quarters over it was registered in with no result there yet:
    /// taken, not open again. Failed there, it is open again.
    pub(crate) awaiting: Vec<String>,
    /// A candidate or a class sat in on holds it from then on: it plans no
    /// credit, but the person has it in mind.
    pub(crate) held: bool,
    /// The person's courses of it.
    pub(crate) courses: Vec<String>,
}

impl SubjectPlan {
    fn normalize(&mut self) {
        for list in [&mut self.planned, &mut self.awaiting, &mut self.courses] {
            list.sort();
            list.dedup();
        }
    }

    /// How a result of it stands, when its record or plan decides that, and
    /// the quarters that say so.
    pub(crate) fn standing(&self) -> Option<(RowStanding, &[String])> {
        if self.passed {
            Some((RowStanding::Passed, &[]))
        } else if !self.planned.is_empty() {
            Some((RowStanding::Planned, &self.planned))
        } else if !self.awaiting.is_empty() {
            Some((RowStanding::Awaiting, &self.awaiting))
        } else {
            None
        }
    }
}

/// Every subject on the person's record or plan.
#[derive(Debug, Default)]
pub(crate) struct SubjectPlans(HashMap<String, SubjectPlan>);

impl SubjectPlans {
    /// The record and plan as they stand for planning `year`, without the
    /// drafts `leaving` names when they are about to leave the plan: a
    /// course's in one year (`move_refusal`).
    pub(crate) fn new(
        workspace: &Value,
        subjects: &SubjectIndex,
        year: i32,
        leaving: Option<(&str, i32)>,
    ) -> Self {
        let mut plans = HashMap::<String, SubjectPlan>::new();
        // Each subject's quarters with a result, so a course failed once and
        // taken again awaits the new quarter's.
        let mut decided = HashMap::<&str, HashSet<String>>::new();
        for grade in array(workspace, "grades").iter().filter(|row| visible(row)) {
            let Some(result) = passed(grade) else {
                continue;
            };
            for subject in subjects.subjects_of(text(grade, "code")) {
                plans.entry(subject.to_owned()).or_default().passed |= result;
                decided
                    .entry(subject)
                    .or_default()
                    .extend(grade_terms(grade));
            }
        }
        let current = text(workspace, "currentTerm");
        let first = format!("{year}-1Q");
        let from = match current {
            current if !current.is_empty() && current < first.as_str() => current,
            _ => first.as_str(),
        };
        let course_subjects: HashMap<_, _> = array(workspace, "courses")
            .iter()
            .filter(|course| visible(course))
            .map(|course| (text(course, "id"), subjects.subjects_of(text(course, "code"))))
            .collect();
        for (term, courses) in course_ids_by_term(workspace) {
            let registered = enrolled_courses(workspace, &term);
            let drafts = plan_states(workspace, &term);
            let term_year = Term::parse(&term).ok().map(|term| term.year);
            let left =
                |id: &str| leaving.is_some_and(|(course, y)| course == id && term_year == Some(y));
            for id in courses.iter().filter(|id| !left(id)) {
                let over = term.as_str() < current && registered.contains(id);
                for &subject in course_subjects.get(id.as_str()).into_iter().flatten() {
                    let plan = plans.entry(subject.to_owned()).or_default();
                    plan.courses.push(id.to_owned());
                    if over {
                        let graded = decided.get(subject).is_some_and(|t| t.contains(&term));
                        if !graded {
                            plan.awaiting.push(term.clone());
                        }
                    } else if term.as_str() >= from {
                        match drafts.get(id.as_str()) {
                            Some(state) if *state != PlanState::Planned => plan.held = true,
                            _ => plan.planned.push(term.clone()),
                        }
                    }
                }
            }
        }
        for plan in plans.values_mut() {
            plan.normalize();
        }
        Self(plans)
    }

    /// The plan of every subject in `subjects` together, which one code names.
    pub(crate) fn of<'a>(&self, subjects: impl IntoIterator<Item = &'a str>) -> SubjectPlan {
        let mut merged = SubjectPlan::default();
        for plan in subjects
            .into_iter()
            .filter_map(|subject| self.0.get(subject))
        {
            merged.passed |= plan.passed;
            merged.held |= plan.held;
            merged.planned.extend_from_slice(&plan.planned);
            merged.awaiting.extend_from_slice(&plan.awaiting);
            merged.courses.extend_from_slice(&plan.courses);
        }
        merged.normalize();
        merged
    }
}

/// Why `offerings` are not added to `term`, if they are not: a course passed,
/// or taken and awaiting its grade, is not added again, and a person plans
/// one class of a subject (`SubjectIndex::one_class_of`), so two in one add,
/// or one beside a class the plan has already, are refused; another class
/// replaces the planned one instead. Each stands as a search shows it
/// (`SubjectPlan::standing`). A wellness practical's classes count in pairs
/// and are held to none of it, and a class the year has already is no new
/// one: adding it again writes only what it lacks.
pub fn add_refusal(
    workspace: &Value,
    subjects: &SubjectIndex,
    term: &str,
    offerings: &[Value],
) -> Result<Option<String>, RuleError> {
    let year = Term::parse(term)?.year;
    let rows = plan_rows(workspace);
    let plans = SubjectPlans::new(workspace, subjects, year, None);
    Ok(offerings_refusal(&rows, subjects, &plans, year, offerings))
}

/// Checks moves of one draft into one destination year, keeping its
/// `SubjectPlans` so several classes or drafts reuse them.
pub(crate) struct MoveCheck<'a> {
    rows: &'a PlanRows<'a>,
    subjects: &'a SubjectIndex,
    plans: SubjectPlans,
    leaving: (&'a str, i32),
    to: i32,
}

impl<'a> MoveCheck<'a> {
    pub(crate) fn new(
        workspace: &'a Value,
        rows: &'a PlanRows<'a>,
        subjects: &'a SubjectIndex,
        (course_id, from): (&'a str, i32),
        to: i32,
    ) -> Self {
        let leaving = (course_id, from);
        Self {
            rows,
            subjects,
            plans: SubjectPlans::new(workspace, subjects, to, Some(leaving)),
            leaving,
            to,
        }
    }

    pub(crate) fn refusal(&self, offering: &Value) -> Option<String> {
        let (course_id, from) = self.leaving;
        let planned_there = self.rows.of_year(self.to).any(|draft| {
            let moved = draft.course_id == course_id && from == self.to;
            !moved
                && draft
                    .offering
                    .is_some_and(|id| offering["id"] == id.as_str())
        });
        if planned_there {
            let code = text(offering, "code");
            return Some(format!(
                "{code} is planned in {} already: change or remove that draft instead.",
                self.to
            ));
        }
        offerings_refusal(
            self.rows,
            self.subjects,
            &self.plans,
            self.to,
            std::slice::from_ref(offering),
        )
    }
}

/// Why the draft of `course_id` in the year of `from_term` does not become
/// `offering` in the year of `to_term`, if it does not. It is checked before
/// anything is taken off the plan, so a refusal leaves both years as they
/// are.
/// - A year that plans the class already keeps that draft and its state:
///   the move would make the two one and give the moved draft's state to
///   both.
/// - Otherwise the class is held to the add's own rule (`add_refusal`), as if
///   the moved draft were off the plan: a chosen class of the subject there
///   is changed or moved instead.
pub fn move_refusal(
    workspace: &Value,
    subjects: &SubjectIndex,
    (course_id, from_term): (&str, &str),
    (offering, to_term): (&Value, &str),
) -> Result<Option<String>, RuleError> {
    let from = Term::parse(from_term)?.year;
    let to = Term::parse(to_term)?.year;
    let rows = plan_rows(workspace);
    Ok(MoveCheck::new(workspace, &rows, subjects, (course_id, from), to).refusal(offering))
}

fn offerings_refusal(
    rows: &PlanRows<'_>,
    subjects: &SubjectIndex,
    plans: &SubjectPlans,
    year: i32,
    offerings: &[Value],
) -> Option<String> {
    let in_year = |offering: &Value| {
        rows.of_year(year).any(|draft| {
            draft
                .offering
                .is_some_and(|id| offering["id"] == id.as_str())
        })
    };
    let mut classes = HashMap::new();
    for offering in offerings.iter().filter(|offering| !in_year(offering)) {
        let code = text(offering, "code");
        let own = subjects.one_class_of(code, &offering["credits"]);
        let refusal = match plans.of(own.iter().copied()).standing() {
            Some((RowStanding::Passed, _)) => Some(format!("{code} is a course passed already.")),
            Some((RowStanding::Awaiting, terms)) => Some(format!(
                "{code} is a course taken in {} and awaiting its grade.",
                terms.join(", ")
            )),
            Some((_, terms)) => Some(format!(
                "{code} is a course planned in {} already: change or move that class instead.",
                terms.join(", ")
            )),
            None => None,
        };
        if refusal.is_some() {
            return refusal;
        }
        for subject in own {
            if let Some(other) = classes.insert(subject, code) {
                return Some(format!(
                    "{other} and {code} are classes of one course: plan one of them."
                ));
            }
        }
    }
    None
}

/// The other classes of `course_id`'s subject chosen in `year`, by course
/// id: choosing it sets them aside as candidates, so the year plans one
/// class of it. None for a wellness practical's class, which counts in
/// pairs, and none beside a candidate.
pub fn chosen_beside(
    workspace: &Value,
    subjects: &SubjectIndex,
    course_id: &str,
    year: i32,
) -> Vec<String> {
    ChosenInYear::new(workspace, subjects, &plan_rows(workspace), year).beside(course_id)
}

/// `chosen_beside` for each draft of `year` that sets a class aside, read in
/// one pass over the year's plan.
pub(crate) fn sets_aside(
    workspace: &Value,
    subjects: &SubjectIndex,
    rows: &PlanRows,
    year: i32,
) -> BTreeMap<String, Vec<String>> {
    let chosen = ChosenInYear::new(workspace, subjects, rows, year);
    rows.of_year(year)
        .map(|draft| draft.course_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| {
            let beside = chosen.beside(id);
            (!beside.is_empty()).then(|| (id.to_owned(), beside))
        })
        .collect()
}

/// A year's chosen classes by the subjects they are a class of.
struct ChosenInYear<'a> {
    courses: HashMap<&'a str, &'a Value>,
    subjects: &'a SubjectIndex,
    by_subject: HashMap<&'a str, BTreeSet<&'a str>>,
}

impl<'a> ChosenInYear<'a> {
    fn new(
        workspace: &'a Value,
        subjects: &'a SubjectIndex,
        rows: &PlanRows<'a>,
        year: i32,
    ) -> Self {
        let mut chosen = Self {
            courses: array(workspace, "courses")
                .iter()
                .filter(|course| visible(course))
                .map(|course| (text(course, "id"), course))
                .collect(),
            subjects,
            by_subject: HashMap::new(),
        };
        for draft in rows
            .of_year(year)
            .filter(|draft| draft.state == PlanState::Planned)
        {
            for subject in chosen.one_class_of(draft.course_id) {
                chosen
                    .by_subject
                    .entry(subject)
                    .or_default()
                    .insert(draft.course_id);
            }
        }
        chosen
    }

    fn one_class_of(&self, id: &str) -> Vec<&'a str> {
        self.courses.get(id).map_or_else(Vec::new, |course| {
            self.subjects
                .one_class_of(text(course, "code"), &course["creditSplit"])
        })
    }

    fn beside(&self, course_id: &str) -> Vec<String> {
        self.one_class_of(course_id)
            .iter()
            .filter_map(|subject| self.by_subject.get(subject))
            .flatten()
            .filter(|id| **id != course_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|id| (*id).to_owned())
            .collect()
    }
}
