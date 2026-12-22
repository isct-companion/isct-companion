//! Stored records the timetable cannot place, which a day's blocks leave out
//! in silence.
use super::times::{meeting_clock, period_pair};
use crate::workspace::contracts::{Course, Membership, PersonalEvent, PlanItem};
use crate::workspace::periods::{teaching_periods, validate_period_range};
use crate::workspace::records::{array, text, text_or_empty, visible};
use crate::workspace::rows::{self, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ScheduleProblemKind {
    /// A course no rule can read.
    Course,
    CourseMeeting,
    /// A weekly event no rule can read.
    Event,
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
    for row in array(workspace, "scheduleOverrides")
        .iter()
        .filter(|row| visible(row))
    {
        let periods =
            period_pair(row).and_then(|periods| periods.map_or(Ok(()), validate_period_range));
        if let Err(error) = periods {
            problems.push(ScheduleProblem {
                kind: ScheduleProblemKind::ScheduleOverride,
                id: text(row, "id").unwrap_or_default().into(),
                title: text(row, "title").unwrap_or_default().into(),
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
