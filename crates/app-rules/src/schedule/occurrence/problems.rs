//! Stored records the timetable cannot place, which a day's blocks leave out
//! in silence.
use super::{meeting_clock, periods};
use crate::error::RuleError;
use crate::workspace::periods::{teaching_periods, validate_period_range};
use crate::workspace::records::{array, text, visible};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ScheduleProblemKind {
    CourseMeeting,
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
        for course in array(workspace, "courses")
            .iter()
            .filter(|row| visible(row))
        {
            for (index, meeting) in course
                .get("meetings")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
            {
                if let Err(error) = meeting_clock(meeting, &teaching_periods) {
                    problems.push(ScheduleProblem {
                        kind: ScheduleProblemKind::CourseMeeting,
                        id: format!("{}:{index}", text(course, "id").unwrap_or_default()),
                        title: text(course, "title").unwrap_or_default().into(),
                        message: error.to_string(),
                    });
                }
            }
        }
    }
    for row in array(workspace, "scheduleOverrides")
        .iter()
        .filter(|row| visible(row))
    {
        if let Some(value) = row.get("periods").filter(|value| !value.is_null()) {
            let validation = periods(Some(value))
                .ok_or_else(|| {
                    RuleError::InvalidInput(
                        "Choose periods from 1 to 12 in ascending order.".into(),
                    )
                })
                .and_then(validate_period_range);
            if let Err(error) = validation {
                problems.push(ScheduleProblem {
                    kind: ScheduleProblemKind::ScheduleOverride,
                    id: text(row, "id").unwrap_or_default().into(),
                    title: text(row, "title").unwrap_or_default().into(),
                    message: error.to_string(),
                });
            }
        }
    }
    problems
}
