//! Which quarters a course belongs to: its placements, its LMS quarters and
//! the term it was saved in.
use crate::schedule::lms_placements::{current_lms_placements, lms_terms};
use crate::workspace::records::{array, text, visible};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Live memberships and plan items: the rows that place a course on the
/// timetable of their quarter.
pub(crate) fn placements(workspace: &Value) -> impl Iterator<Item = &Value> {
    array(workspace, "memberships")
        .iter()
        .chain(array(workspace, "planItems"))
        .filter(|row| visible(row))
}

fn visible_courses(workspace: &Value) -> impl Iterator<Item = &Value> {
    array(workspace, "courses")
        .iter()
        .filter(|row| visible(row))
}

pub fn planned_courses<'a>(workspace: &'a Value, term: &str) -> HashSet<&'a str> {
    array(workspace, "planItems")
        .iter()
        .filter(|row| visible(row) && row["termId"] == term)
        .filter_map(|row| text(row, "courseId"))
        .collect()
}

/// Course actions shown by the timetable panel and course editor.
pub(crate) fn placement_actions(
    workspace: &Value,
    term: &str,
) -> BTreeMap<String, CoursePlacementActions> {
    let planned = planned_courses(workspace, term);
    let mut manual = HashSet::new();
    let mut lms = HashMap::new();
    let lms_placements = current_lms_placements(workspace);
    for row in array(workspace, "memberships") {
        let Some(id) = text(row, "courseId") else {
            continue;
        };
        if row["id"]
            .as_str()
            .is_some_and(|id| lms_placements.contains(id))
        {
            let (shown, can_restore) = lms.entry(id).or_insert((false, false));
            let is_visible = visible(row);
            *shown |= is_visible;
            *can_restore |= !is_visible;
        } else if row["evidence"]["provider"] == "manual" && visible(row) {
            manual.insert(id);
        }
    }
    visible_courses(workspace)
        .filter_map(|course| {
            let id = text(course, "id")?;
            let owned = course["source"]["provider"] == "manual";
            let timetable = if owned {
                Some(CourseTimetableControl::Manual {
                    visible: manual.contains(id),
                })
            } else {
                lms.get(id)
                    .map(|&(visible, can_restore)| CourseTimetableControl::Lms {
                        visible,
                        can_restore,
                    })
            };
            Some((
                id.into(),
                CoursePlacementActions {
                    can_remove_plan: planned.contains(id),
                    owned,
                    timetable,
                },
            ))
        })
        .collect()
}

fn saved_term(course: &Value) -> Option<&str> {
    // A catalog copy's term records where it was first saved. The plan,
    // membership or independent LMS record owns its current affiliation.
    if course.pointer("/source/provider").and_then(Value::as_str) == Some("kyomu") {
        return None;
    }
    text(course, "termId")
}

#[derive(Eq, Hash, PartialEq)]
enum CourseKey<'a> {
    Local(&'a str),
    Lms(u64),
    Offering(&'a str),
}

fn lms_keys(id: Option<u64>, offering: Option<&str>) -> impl Iterator<Item = CourseKey<'_>> {
    id.map(CourseKey::Lms).into_iter().chain(
        offering
            .filter(|id| !id.is_empty())
            .map(CourseKey::Offering),
    )
}

struct ActiveTerms<'a>(HashMap<CourseKey<'a>, Vec<String>>);

impl<'a> ActiveTerms<'a> {
    fn new(workspace: &'a Value) -> Self {
        let mut terms = HashMap::<_, Vec<_>>::new();
        for row in placements(workspace).filter(|row| text(row, "status") != Some("withdrawn")) {
            if let (Some(id), Some(term)) = (text(row, "courseId"), text(row, "termId")) {
                terms
                    .entry(CourseKey::Local(id))
                    .or_default()
                    .push(term.into());
            }
        }
        for row in array(workspace, "lmsCourses")
            .iter()
            .filter(|row| visible(row) && row["hidden"] != true)
        {
            let quarters = lms_terms(row);
            for key in lms_keys(row["lmsId"].as_u64(), text(row, "offeringId")) {
                terms
                    .entry(key)
                    .or_default()
                    .extend(quarters.iter().cloned());
            }
        }
        Self(terms)
    }

    fn of<'b>(&'b self, course: &'b Value) -> impl Iterator<Item = &'b str> {
        text(course, "id")
            .map(CourseKey::Local)
            .into_iter()
            .chain(lms_keys(
                course["lmsCourseId"].as_u64(),
                text(course, "offeringId"),
            ))
            .filter_map(|key| self.0.get(&key))
            .flatten()
            .map(String::as_str)
    }

    fn including_saved<'b>(&'b self, course: &'b Value) -> impl Iterator<Item = &'b str> {
        saved_term(course).into_iter().chain(self.of(course))
    }
}

pub(crate) fn lecture_courses<'a>(workspace: &'a Value, term: Option<&str>) -> Vec<&'a Value> {
    let active = ActiveTerms::new(workspace);
    visible_courses(workspace)
        .filter(|course| {
            active
                .of(course)
                .any(|quarter| term.is_none_or(|term| term == quarter))
        })
        .collect()
}

/// Every quarter a course belongs to, including its active placements and LMS quarters.
pub(crate) fn course_terms(workspace: &Value, course: &Value) -> Vec<String> {
    let active = ActiveTerms::new(workspace);
    let mut terms: Vec<_> = active.including_saved(course).map(str::to_owned).collect();
    terms.sort_unstable();
    terms.dedup();
    terms
}

/// Index course affiliations once when building records for every quarter.
pub(crate) fn course_ids_by_term(workspace: &Value) -> BTreeMap<String, HashSet<&str>> {
    let active = ActiveTerms::new(workspace);
    let mut by_term = BTreeMap::<String, HashSet<&str>>::new();
    for course in visible_courses(workspace) {
        if let Some(id) = text(course, "id") {
            for term in active.including_saved(course) {
                by_term.entry(term.to_owned()).or_default().insert(id);
            }
        }
    }
    by_term
}

/// The quarter's courses, including independently saved courses off the timetable.
pub(crate) fn term_courses<'a>(workspace: &'a Value, term: &str) -> Vec<&'a Value> {
    let active = ActiveTerms::new(workspace);
    visible_courses(workspace)
        .filter(|course| active.including_saved(course).any(|t| t == term))
        .collect()
}

pub(crate) fn has_courses(workspace: &Value) -> bool {
    let active = ActiveTerms::new(workspace);
    visible_courses(workspace).any(|course| active.including_saved(course).next().is_some())
}

/// Quarters with placements or independently saved courses.
pub(crate) fn placement_terms(workspace: &Value) -> impl Iterator<Item = &str> {
    visible_courses(workspace)
        .filter_map(saved_term)
        .chain(placements(workspace).filter_map(|row| text(row, "termId")))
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
    pub can_remove_plan: bool,
    /// The person made this course: every field is theirs to edit, and it can
    /// be deleted. The school sets the rest of any other course.
    pub owned: bool,
    pub timetable: Option<CourseTimetableControl>,
}
