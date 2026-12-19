//! A term's timetable as a template: its week, and what clashes in it.
use super::conflicts::{mark_conflicts, overlap};
use super::contracts::{Occurrence, OccurrenceKind};
use super::courses::{meeting_occurrence, scheduled_courses};
use super::events::personal_occurrence;
use super::times::meets_on;
use crate::error::RuleError;
use crate::rooms::Rooms;
use crate::schedule::agenda_layout::place_on_grid;
use crate::schedule::alternation;
use crate::schedule::axis::{axis_for_occurrences, TimetableAxis};
use crate::workspace::dates::{add_days, Term};
use crate::workspace::periods::teaching_periods;
use crate::workspace::records::{array, text, text_or_empty, visible};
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
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub courses: Vec<Value>,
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
}

/// The days from Monday a week of `term` shows: Monday to Friday, on to
/// Saturday or Sunday when a course or a weekly event of the quarter meets
/// then every week.
pub(crate) fn week_length(workspace: &Value, term: &str) -> u8 {
    let courses = scheduled_courses(workspace, term);
    let course_days = courses
        .iter()
        .filter_map(|course| course.get("meetings").and_then(Value::as_array))
        .flatten()
        .filter_map(|meeting| meeting.get("days").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_u64)
        .collect::<Vec<_>>();
    let event_days = array(workspace, "events")
        .iter()
        .filter(|row| visible(row) && text(row, "termId") == Some(term))
        .filter_map(|row| row.get("days").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_u64);
    course_days
        .into_iter()
        .chain(event_days)
        .filter(|day| (6..=7).contains(day))
        .max()
        .map_or(5, |day| day as u8)
}

pub(crate) fn planning_week(
    workspace: &Value,
    rooms: &Rooms,
    term: &str,
) -> Result<PlanningWeek, RuleError> {
    Term::parse(term)?;
    let teaching_periods = teaching_periods(workspace)?;
    let courses = scheduled_courses(workspace, term);
    let events: Vec<_> = array(workspace, "events")
        .iter()
        .filter(|row| visible(row) && text(row, "termId") == Some(term))
        .collect();
    let mut days = Vec::new();
    let mut conflict_count = 0;
    let mut conflicts = Vec::new();
    for day in 1..=7_u8 {
        let date = add_days("2000-01-02", i64::from(day))?;
        let mut blocks = Vec::new();
        for course in &courses {
            for (index, meeting) in array(course, "meetings").iter().enumerate() {
                if !meets_on(meeting, day) {
                    continue;
                }
                let key = format!("{}-{index}-{day}", text_or_empty(course, "id"));
                let block =
                    meeting_occurrence(course, meeting, key, &date, rooms, &teaching_periods);
                blocks.extend(block.map(|block| Occurrence {
                    alternation: alternation::template(workspace, course, term),
                    ..block
                }));
            }
        }
        alternation::pair_blocks(&mut blocks)?;
        let on_day = events.iter().filter(|event| meets_on(event, day));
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

/// Adds every clash of the day to `conflicts`, once per course in it, and
/// counts the pairs of blocks which overlap.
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
            overlapping += 1;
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
    })
}

/// The latest quarter before `term` with weekly events, and how many.
fn carry_over(workspace: &Value, term: &str) -> Option<EventCarryOver> {
    let mut earlier = BTreeMap::<&str, usize>::new();
    for event in array(workspace, "events").iter().filter(|row| visible(row)) {
        if let Some(from) = text(event, "termId").filter(|from| *from < term) {
            *earlier.entry(from).or_default() += 1;
        }
    }
    let (from, count) = earlier.pop_last()?;
    Some(EventCarryOver {
        term_id: from.into(),
        count,
    })
}
