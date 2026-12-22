//! Stored records the timetable cannot place, which a day's blocks leave out
//! in silence.
use super::times::meeting_clock;
use crate::workspace::contracts::{
    Assignment, Course, IntensiveSchedule, Membership, PersonalEvent, PlanItem, ScheduleOverride,
};
use crate::workspace::periods::{teaching_periods, validate_period_range};
use crate::workspace::records::{array, text_or_empty, visible};
use crate::workspace::rows::{self, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ScheduleProblemKind {
    /// An assignment no rule can read.
    Assignment,
    /// A course no rule can read.
    Course,
    CourseMeeting,
    /// A weekly event no rule can read.
    Event,
    /// An intensive course's days no rule can read.
    IntensiveSchedule,
    /// A membership or plan item no rule can read.
    Placement,
    ScheduleOverride,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleProblem {
    pub kind: ScheduleProblemKind,
    pub id: String,
    pub title: String,
    pub message: String,
}

/// Stored user records the schedule skips or leaves unapplied. Read models
/// stay available; the agent lists these so the person can repair or delete
/// them.
pub fn schedule_problems(workspace: &Value) -> Vec<ScheduleProblem> {
    let mut problems = Vec::new();
    if let Ok(teaching_periods) = teaching_periods(workspace) {
        for row in array(workspace, "courses")
            .iter()
            .filter(|row| visible(row))
        {
            let mut report = |id: String, message: String| {
                problems.push(ScheduleProblem {
                    kind: ScheduleProblemKind::CourseMeeting,
                    id,
                    title: text_or_empty(row, "title").into(),
                    message,
                });
            };
            let id = text_or_empty(row, "id");
            let course = rows::read::<Course>(row);
            for (index, meeting) in course.iter().flat_map(|row| &row.meetings).enumerate() {
                if let Err(error) = meeting_clock(meeting, &teaching_periods) {
                    report(format!("{id}:{index}"), error.to_string());
                }
            }
        }
    }
    problems.extend(unreadable::<Assignment>(
        workspace,
        ScheduleProblemKind::Assignment,
    ));
    problems.extend(unreadable::<Course>(workspace, ScheduleProblemKind::Course));
    problems.extend(unreadable::<PersonalEvent>(
        workspace,
        ScheduleProblemKind::Event,
    ));
    problems.extend(unreadable::<Membership>(
        workspace,
        ScheduleProblemKind::Placement,
    ));
    problems.extend(unreadable::<PlanItem>(
        workspace,
        ScheduleProblemKind::Placement,
    ));
    problems.extend(unreadable::<IntensiveSchedule>(
        workspace,
        ScheduleProblemKind::IntensiveSchedule,
    ));
    problems.extend(unreadable::<ScheduleOverride>(
        workspace,
        ScheduleProblemKind::ScheduleOverride,
    ));
    for change in rows::all::<ScheduleOverride>(workspace) {
        let Some((first, last)) = change.periods else {
            continue;
        };
        if let Err(error) = validate_period_range([first, last]) {
            problems.push(ScheduleProblem {
                kind: ScheduleProblemKind::ScheduleOverride,
                id: change.meta.id,
                title: change.title.unwrap_or_default(),
                message: error.to_string(),
            });
        }
    }
    problems
}

/// The visible rows no rule can read, which every screen leaves out.
fn unreadable<T: Row>(workspace: &Value, kind: ScheduleProblemKind) -> Vec<ScheduleProblem> {
    array(workspace, T::FIELD)
        .iter()
        .filter(|row| visible(row))
        .filter_map(|row| {
            Some(ScheduleProblem {
                kind,
                id: text_or_empty(row, "id").into(),
                title: text_or_empty(row, "title").into(),
                message: T::deserialize(row).err()?.to_string(),
            })
        })
        .collect()
}
