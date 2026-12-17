use super::{array, text, visible, CoursePlacementActions, CourseTimetableControl};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Live memberships and plan items: the rows that place a course on the
/// timetable of their quarter.
pub(super) fn placements(workspace: &Value) -> impl Iterator<Item = &Value> {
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

pub(crate) fn planned_courses<'a>(workspace: &'a Value, term: &str) -> HashSet<&'a str> {
    array(workspace, "planItems")
        .iter()
        .filter(|row| visible(row) && row["termId"] == term)
        .filter_map(|row| text(row, "courseId"))
        .collect()
}

/// Course actions shown by the timetable panel and course editor.
pub(super) fn placement_actions(
    workspace: &Value,
    term: &str,
) -> BTreeMap<String, CoursePlacementActions> {
    let planned = planned_courses(workspace, term);
    let mut manual = HashSet::new();
    let mut lms = HashMap::new();
    let lms_placements = crate::data::lms_visibility::current_lms_placements(workspace);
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
                    can_delete_course: owned,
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
            let quarters = crate::data::lms_terms(row);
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

pub(super) fn lecture_courses<'a>(workspace: &'a Value, term: Option<&str>) -> Vec<&'a Value> {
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

/// The quarters whose records list an assignment: those of its course. Work
/// of a course in no quarter (a catalog course off the timetable, or one that
/// is gone) lists in the quarter the catalog copy was saved for, else the one
/// its deadline falls in, so whatever the full record shows, a quarter does.
pub(super) struct AssignmentTerms<'a> {
    workspace: &'a Value,
    by_course: HashMap<&'a str, Vec<String>>,
}

impl<'a> AssignmentTerms<'a> {
    pub(super) fn new(workspace: &'a Value) -> Self {
        let active = ActiveTerms::new(workspace);
        let by_course = visible_courses(workspace)
            .filter_map(|course| {
                let mut terms: Vec<String> =
                    active.including_saved(course).map(str::to_owned).collect();
                if terms.is_empty() {
                    terms.extend(text(course, "termId").map(str::to_owned));
                }
                Some((text(course, "id")?, terms))
            })
            .collect();
        Self {
            workspace,
            by_course,
        }
    }

    pub(super) fn of(&self, assignment: &Value) -> Vec<String> {
        let course = text(assignment, "courseId").and_then(|id| self.by_course.get(id));
        if let Some(terms) = course.filter(|terms| !terms.is_empty()) {
            return terms.clone();
        }
        text(assignment, "dueAt")
            .and_then(|due| super::parse_timestamp(due).ok())
            .and_then(|due| {
                crate::data::current_term_for(self.workspace, super::japan_today(due.into()))
            })
            .or_else(|| text(self.workspace, "currentTerm").map(str::to_owned))
            .into_iter()
            .collect()
    }

    /// Every assignment id by the quarters that list it, with each quarter
    /// that has a course.
    pub(super) fn index(&self) -> BTreeMap<String, HashSet<&'a str>> {
        let mut ids: BTreeMap<String, HashSet<&'a str>> = self
            .by_course
            .values()
            .flatten()
            .map(|term| (term.clone(), HashSet::new()))
            .collect();
        for row in array(self.workspace, "assignments")
            .iter()
            .filter(|row| visible(row))
        {
            let Some(id) = text(row, "id") else { continue };
            for term in self.of(row) {
                ids.entry(term).or_default().insert(id);
            }
        }
        ids
    }
}

/// The quarter's courses, including independently saved courses off the timetable.
pub(crate) fn term_courses<'a>(workspace: &'a Value, term: &str) -> Vec<&'a Value> {
    let active = ActiveTerms::new(workspace);
    visible_courses(workspace)
        .filter(|course| active.including_saved(course).any(|t| t == term))
        .collect()
}

pub(super) fn has_courses(workspace: &Value) -> bool {
    let active = ActiveTerms::new(workspace);
    visible_courses(workspace).any(|course| active.including_saved(course).next().is_some())
}

/// Quarters with placements or independently saved courses.
pub(crate) fn placement_terms(workspace: &Value) -> impl Iterator<Item = &str> {
    visible_courses(workspace)
        .filter_map(saved_term)
        .chain(placements(workspace).filter_map(|row| text(row, "termId")))
}
