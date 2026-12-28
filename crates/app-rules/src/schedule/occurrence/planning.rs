//! A term's timetable as a template: its week, and what clashes in it.
use super::conflicts::{mark_conflicts, overlap};
use super::contracts::{Occurrence, OccurrenceKind};
use super::courses::{course_note, meeting_occurrence, scheduled_courses};
use super::events::personal_occurrence;
use crate::error::RuleError;
use crate::rooms::Rooms;
use crate::schedule::agenda_layout::place_on_grid;
use crate::schedule::alternation;
use crate::schedule::axis::{axis_for_occurrences, TimetableAxis};
use crate::schedule::course_scope::{plan_states, PlanState};
use crate::workspace::contracts::PersonalEvent;
use crate::workspace::dates::{add_days, Term};
use crate::workspace::periods::teaching_periods;
use crate::workspace::rows;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct PlanningDay {
    pub day: u8,
    pub blocks: Vec<Occurrence>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct PlanningWeek {
    pub courses: Vec<crate::workspace::contracts::Course>,
    pub days: Vec<PlanningDay>,
    /// The days from Monday a week of the quarter shows (`week_length`).
    pub week_length: u8,
    pub axis: TimetableAxis,
    pub conflict_count: usize,
    /// Every clash, once per course involved, so a shell can explain a
    /// red block without re-deriving overlaps.
    pub conflicts: Vec<CourseConflict>,
    /// The latest earlier quarter with weekly events, offered while this
    /// quarter has none of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub carry_over: Option<EventCarryOver>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct EventCarryOver {
    pub term_id: String,
    pub count: usize,
}

/// One meeting of a course that overlaps another block in the quarter template.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CourseConflict {
    pub course_id: String,
    /// 1 = Monday … 7 = Sunday.
    pub day: u8,
    /// This course's meeting, not the overlap window.
    pub start_time: String,
    pub end_time: String,
    /// The other course; absent when the other block is a personal event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub with_course_id: Option<String>,
    pub with_title: String,
    /// One of the two is a candidate: they overlap, but it is no clash.
    pub candidate: bool,
}

/// The days from Monday a week of `term` shows: Monday to Friday, on to
/// Saturday or Sunday when a course or a weekly event of the quarter meets
/// then every week.
pub(crate) fn week_length(workspace: &Value, term: &str) -> u8 {
    let courses = scheduled_courses(workspace, term);
    let course_days = courses
        .iter()
        .flat_map(|course| &course.meetings)
        .flat_map(|meeting| &meeting.days)
        .copied();
    let event_days = term_events(workspace, term).flat_map(|event| event.days);
    course_days
        .chain(event_days)
        .filter(|day| (6..=7).contains(day))
        .max()
        .unwrap_or(5)
}

fn term_events<'a>(
    workspace: &'a Value,
    term: &'a str,
) -> impl Iterator<Item = PersonalEvent> + 'a {
    rows::all::<PersonalEvent>(workspace).filter(move |event| event.term_id == term)
}

pub(crate) fn planning_week(
    workspace: &Value,
    rooms: &Rooms,
    term: &str,
) -> Result<PlanningWeek, RuleError> {
    Term::parse(term)?;
    let teaching_periods = teaching_periods(workspace)?;
    let courses = scheduled_courses(workspace, term);
    let states = plan_states(workspace, term);
    let events: Vec<_> = term_events(workspace, term).collect();
    let mut days = Vec::new();
    let mut conflict_count = 0;
    let mut conflicts = Vec::new();
    for day in 1..=7_u8 {
        let date = add_days("2000-01-02", i64::from(day))?;
        let mut blocks = Vec::new();
        for course in &courses {
            for (index, meeting) in course.meetings.iter().enumerate() {
                if !meeting.days.contains(&day) {
                    continue;
                }
                let key = format!("{}-{index}-{day}", course.meta.id);
                let block =
                    meeting_occurrence(course, meeting, key, &date, rooms, &teaching_periods);
                let state = states.get(course.meta.id.as_str()).copied();
                blocks.extend(block.map(|block| Occurrence {
                    alternation: alternation::template(workspace, course, term),
                    note: course_note(course),
                    candidate: (state == Some(PlanState::Candidate)).then_some(true),
                    attending: (state == Some(PlanState::Attending)).then_some(true),
                    ..block
                }));
            }
        }
        alternation::pair_blocks(&mut blocks)?;
        let on_day = events.iter().filter(|event| event.days.contains(&day));
        blocks.extend(on_day.filter_map(|event| personal_occurrence(event, &date, day)));
        conflict_count += list_conflicts(&blocks, day, &mut conflicts)?;
        mark_conflicts(&mut blocks)?;
        blocks.sort_by(|left, right| {
            left.start_time
                .cmp(&right.start_time)
                .then(left.key.cmp(&right.key))
        });
        // Clashing classes sit side by side, as the week's agenda draws them.
        place_on_grid(&mut blocks, &teaching_periods);
        days.push(PlanningDay { day, blocks });
    }
    let axis = axis_for_occurrences(&teaching_periods, days.iter().flat_map(|day| &day.blocks))?;
    Ok(PlanningWeek {
        week_length: week_length(workspace, term),
        carry_over: events
            .is_empty()
            .then(|| carry_over(workspace, term))
            .flatten(),
        courses,
        days,
        axis,
        conflict_count,
        conflicts,
    })
}

/// Adds every overlap of the day to `conflicts`, once per course in it, and
/// counts the pairs of blocks which clash. A candidate's overlaps are listed
/// as such and clash with nothing.
fn list_conflicts(
    blocks: &[Occurrence],
    day: u8,
    conflicts: &mut Vec<CourseConflict>,
) -> Result<usize, RuleError> {
    let mut overlapping = 0;
    for (index, left) in blocks.iter().enumerate() {
        for right in &blocks[index + 1..] {
            if !overlap(left, right)? {
                continue;
            }
            if left.candidate != Some(true) && right.candidate != Some(true) {
                overlapping += 1;
            }
            conflicts.extend(course_conflict(left, right, day));
            conflicts.extend(course_conflict(right, left, day));
        }
    }
    Ok(overlapping)
}

/// `own` clashing with `other`, when `own` is a class of another course.
fn course_conflict(own: &Occurrence, other: &Occurrence, day: u8) -> Option<CourseConflict> {
    let course_id = own
        .course_id
        .clone()
        .filter(|_| own.kind == OccurrenceKind::Course)?;
    (other.course_id.as_ref() != Some(&course_id)).then(|| CourseConflict {
        course_id,
        day,
        start_time: own.start_time.clone(),
        end_time: own.end_time.clone(),
        with_course_id: other.course_id.clone(),
        with_title: other.title.clone(),
        candidate: own.candidate == Some(true) || other.candidate == Some(true),
    })
}

/// The latest quarter before `term` with weekly events, and how many.
fn carry_over(workspace: &Value, term: &str) -> Option<EventCarryOver> {
    let mut earlier = BTreeMap::<String, usize>::new();
    for event in rows::all::<PersonalEvent>(workspace) {
        if event.term_id.as_str() < term {
            *earlier.entry(event.term_id).or_default() += 1;
        }
    }
    let (term_id, count) = earlier.pop_last()?;
    Some(EventCarryOver { term_id, count })
}
