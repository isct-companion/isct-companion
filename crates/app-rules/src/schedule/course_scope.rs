//! Which quarters a course belongs to: its placements, its LMS quarters and
//! the term it was saved in.
use crate::schedule::lms_placements::{current_lms_placements, lms_terms};
use crate::schedule::plan_rows::plan_rows;
use crate::workspace::contracts::{Course, Membership, PlanItem, SourceProvider};
use crate::workspace::records::{array, text, visible};
use crate::workspace::rows::{self, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// The courses the person takes, by quarter: the live memberships they did not
/// withdraw from. A plan item only tries a course out.
pub fn enrolments(workspace: &Value) -> impl Iterator<Item = Membership> + '_ {
    rows::all::<Membership>(workspace).filter(Membership::enrolled)
}

/// What places a course on the timetable of a quarter: an enrolment or a plan
/// item.
pub(crate) struct Placement {
    pub(crate) term_id: String,
    /// A plan item may name an offering no course was made of yet.
    pub(crate) course_id: Option<String>,
}

pub(crate) fn placements(workspace: &Value) -> impl Iterator<Item = Placement> + '_ {
    let enrolments = enrolments(workspace).map(|row| Placement {
        term_id: row.term_id,
        course_id: Some(row.course_id),
    });
    enrolments.chain(rows::all::<PlanItem>(workspace).map(|row| Placement {
        term_id: row.term_id,
        course_id: row.course_id,
    }))
}

/// The courses the live plan items of `term` name, registered or not: what a
/// plan edit may act on. A registered one is no draft (`plan_states`).
pub fn planned_courses<'a>(workspace: &'a Value, term: &str) -> HashSet<&'a str> {
    plan_rows(workspace)
        .drafts
        .into_iter()
        .filter(|draft| draft.term_id == term)
        .map(|draft| draft.course_id)
        .collect()
}

/// The courses with a membership of `term` not withdrawn from: the school,
/// the LMS or the person put them on its timetable, so they are registered
/// there. A course withdrawn from is planned again only by a draft.
pub(crate) fn enrolled_courses(workspace: &Value, term: &str) -> HashSet<String> {
    enrolments(workspace)
        .filter(|row| row.term_id == term)
        .map(|row| row.course_id)
        .collect()
}

/// What a draft is to the person: chosen for the plan, still being weighed,
/// or a class they sit in on without registering it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum PlanState {
    /// Chosen: its credits count towards the plan.
    #[default]
    Planned,
    /// On the timetable to weigh, not chosen yet: it adds no credits and
    /// makes no clash of its own.
    Candidate,
    /// Attended without registering: a real class, which earns no credit.
    Attending,
}

impl PlanState {
    /// The state a plan item records; an unknown or missing one is chosen.
    pub fn of(row: &Value) -> Self {
        match text(row, "state") {
            Some("candidate") => Self::Candidate,
            Some("attending") => Self::Attending,
            _ => Self::Planned,
        }
    }

    pub fn stored(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Candidate => "candidate",
            Self::Attending => "attending",
        }
    }

    /// The state a new draft of `term` starts in. A quarter that has begun
    /// is past registering for, so a class added to it is one the person
    /// sits in on; a later quarter's is a plan.
    pub fn new_in(workspace: &Value, term: &str) -> Self {
        match text(workspace, "currentTerm") {
            Some(current) if !current.is_empty() && term <= current => Self::Attending,
            _ => Self::Planned,
        }
    }
}

/// The drafts of `term` by course, each in its state. A course with a
/// membership of the quarter is registered, whatever a draft of it says, so
/// it is no draft (`enrolled_courses`).
pub fn plan_states<'a>(workspace: &'a Value, term: &str) -> HashMap<&'a str, PlanState> {
    let enrolled = enrolled_courses(workspace, term);
    let mut states = HashMap::new();
    for draft in plan_rows(workspace).drafts {
        if draft.term_id != term || enrolled.contains(draft.course_id) {
            continue;
        }
        // Of two records of one draft, the one not simply chosen says what
        // it is.
        let state = draft.state;
        states
            .entry(draft.course_id)
            .and_modify(|kept| {
                if *kept == PlanState::Planned {
                    *kept = state;
                }
            })
            .or_insert(state);
    }
    states
}

/// Course actions shown by the timetable panel and course editor.
pub(crate) fn placement_actions(
    workspace: &Value,
    term: &str,
) -> BTreeMap<String, CoursePlacementActions> {
    let drafts = plan_states(workspace, term);
    let manual: HashSet<_> = enrolments(workspace)
        .filter(Membership::is_manual)
        .map(|row| row.course_id)
        .collect();
    let mut lms = HashMap::new();
    let lms_placements = current_lms_placements(workspace);
    // A quarter the person took a course off is a deleted membership.
    for row in array(workspace, Membership::FIELD) {
        let Ok(membership) = rows::read::<Membership>(row) else {
            continue;
        };
        if lms_placements.contains(&membership.meta.id) {
            let is_visible = visible(row) && membership.enrolled();
            let (shown, can_restore) = lms.entry(membership.course_id).or_insert((false, false));
            *shown |= is_visible;
            *can_restore |= !visible(row);
        }
    }
    rows::all::<Course>(workspace)
        .map(|course| {
            let id = course.meta.id.as_str();
            let owned = course.is_own();
            let timetable = if owned {
                Some(CourseTimetableControl::Manual { visible: manual.contains(id) })
            } else {
                lms.get(id)
                    .map(|&(visible, can_restore)| CourseTimetableControl::Lms {
                        visible,
                        can_restore,
                    })
            };
            let actions = CoursePlacementActions {
                plan_state: drafts.get(id).copied(),
                owned,
                timetable,
            };
            (course.meta.id, actions)
        })
        .collect()
}

fn saved_term(course: &Course) -> Option<&str> {
    // A catalog copy's term records where it was first saved. The plan,
    // membership or independent LMS record owns its current affiliation.
    (course.source.provider != SourceProvider::Kyomu).then_some(&course.term_id)
}

/// The quarters each course is active in, by what names the course there: its
/// own id, its LMS course and its offering.
#[derive(Default)]
struct ActiveTerms {
    local: HashMap<String, Vec<String>>,
    lms: HashMap<u64, Vec<String>>,
    offering: HashMap<String, Vec<String>>,
}

impl ActiveTerms {
    fn new(workspace: &Value) -> Self {
        let mut terms = Self::default();
        for row in placements(workspace) {
            if let Some(id) = row.course_id {
                terms.local.entry(id).or_default().push(row.term_id);
            }
        }
        for row in array(workspace, "lmsCourses")
            .iter()
            .filter(|row| visible(row) && row["hidden"] != true)
        {
            let quarters = lms_terms(row);
            if let Some(id) = row["lmsId"].as_u64() {
                terms.lms.entry(id).or_default().extend(quarters.clone());
            }
            if let Some(id) = text(row, "offeringId").filter(|id| !id.is_empty()) {
                let known = terms.offering.entry(id.into()).or_default();
                known.extend(quarters);
            }
        }
        terms
    }

    fn of<'b>(&'b self, course: &'b Course) -> impl Iterator<Item = &'b str> {
        let lms = course.lms_course_id.and_then(|id| self.lms.get(&id));
        let offering = course.offering_id.as_ref();
        [
            self.local.get(&course.meta.id),
            lms,
            offering.and_then(|id| self.offering.get(id)),
        ]
        .into_iter()
        .flatten()
        .flatten()
        .map(String::as_str)
    }

    fn including_saved<'b>(&'b self, course: &'b Course) -> impl Iterator<Item = &'b str> {
        saved_term(course).into_iter().chain(self.of(course))
    }
}

pub(crate) fn lecture_courses(workspace: &Value, term: Option<&str>) -> Vec<Course> {
    let active = ActiveTerms::new(workspace);
    rows::all::<Course>(workspace)
        .filter(|course| {
            active
                .of(course)
                .any(|quarter| term.is_none_or(|term| term == quarter))
        })
        .collect()
}

/// Every quarter a course belongs to, including its active placements and LMS quarters.
pub(crate) fn course_terms(workspace: &Value, course: &Course) -> Vec<String> {
    let active = ActiveTerms::new(workspace);
    let mut terms: Vec<_> = active.including_saved(course).map(str::to_owned).collect();
    terms.sort_unstable();
    terms.dedup();
    terms
}

/// Index course affiliations once when building records for every quarter.
pub(crate) fn course_ids_by_term(workspace: &Value) -> BTreeMap<String, HashSet<String>> {
    let active = ActiveTerms::new(workspace);
    let mut by_term = BTreeMap::<String, HashSet<String>>::new();
    for course in rows::all::<Course>(workspace) {
        for term in active.including_saved(&course) {
            let ids = by_term.entry(term.to_owned()).or_default();
            ids.insert(course.meta.id.clone());
        }
    }
    by_term
}

/// The quarter's courses, including independently saved courses off the timetable.
pub(crate) fn term_courses(workspace: &Value, term: &str) -> Vec<Course> {
    let active = ActiveTerms::new(workspace);
    rows::all::<Course>(workspace)
        .filter(|course| active.including_saved(course).any(|t| t == term))
        .collect()
}

pub(crate) fn has_courses(workspace: &Value) -> bool {
    let active = ActiveTerms::new(workspace);
    rows::all::<Course>(workspace).any(|course| active.including_saved(&course).next().is_some())
}

/// Quarters with placements or independently saved courses.
pub(crate) fn placement_terms(workspace: &Value) -> BTreeSet<String> {
    rows::all::<Course>(workspace)
        .filter_map(|course| saved_term(&course).map(str::to_owned))
        .chain(placements(workspace).map(|row| row.term_id))
        .collect()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CourseTimetableControl {
    Manual {
        visible: bool,
    },
    Lms {
        visible: bool,
        #[serde(rename = "canRestore")]
        can_restore: bool,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CoursePlacementActions {
    /// What the draft is to the person; none for a course the school or the
    /// LMS places, or the person made by hand: only a draft leaves the plan.
    pub plan_state: Option<PlanState>,
    /// The person made this course: every field is theirs to edit, and it can
    /// be deleted. The school sets the rest of any other course.
    pub owned: bool,
    pub timetable: Option<CourseTimetableControl>,
}
