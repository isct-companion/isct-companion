//! Stored records the timetable cannot place, which a day's blocks leave out
//! in silence.
use super::times::meeting_clock;
use crate::workspace::contracts::{ScheduleOverride, Workspace};
use crate::workspace::periods::{clock_for_periods, teaching_periods};
use crate::workspace::rows;
use serde::{Deserialize, Serialize};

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
    /// An intensive course's days no rule can read, or one of them.
    IntensiveSchedule,
    /// A membership or plan item no rule can read.
    Placement,
    ScheduleOverride,
    /// A session record of the person's no rule can read.
    SessionRecord,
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
/// them. One this version cannot read at all is no row (`user_document`).
pub fn schedule_problems(workspace: &Workspace) -> Vec<ScheduleProblem> {
    use ScheduleProblemKind as Kind;
    let mut problems = Vec::new();
    if let Ok(teaching_periods) = teaching_periods(workspace) {
        for schedule in rows::visible(&workspace.intensive_schedules) {
            let course = rows::by_id(&workspace.courses, &schedule.course_id);
            for day in schedule.days.iter().flatten() {
                let Some((first, last)) = day.periods else {
                    continue;
                };
                if let Err(error) = clock_for_periods(&teaching_periods, [first, last]) {
                    problems.push(ScheduleProblem {
                        kind: Kind::IntensiveSchedule,
                        id: format!("{}:{}", schedule.meta.id, day.date),
                        title: course.map(|row| row.title.clone()).unwrap_or_default(),
                        message: error.to_string(),
                    });
                }
            }
        }
        for course in rows::visible(&workspace.courses) {
            for (index, meeting) in course.meetings.iter().enumerate() {
                if let Err(error) = meeting_clock(meeting, &teaching_periods) {
                    problems.push(ScheduleProblem {
                        kind: Kind::CourseMeeting,
                        id: format!("{}:{index}", course.meta.id),
                        title: course.title.clone(),
                        message: error.to_string(),
                    });
                }
            }
        }
    }
    for ScheduleOverride { meta, change } in rows::visible(&workspace.schedule_overrides) {
        if let Err(error) = change.validate() {
            problems.push(ScheduleProblem {
                kind: Kind::ScheduleOverride,
                id: meta.id.clone(),
                title: change.title.clone().unwrap_or_default(),
                message: error.to_string(),
            });
        }
    }
    for row in rows::visible(&workspace.session_records) {
        if let Err(error) = crate::schedule::session_diff::record_from_row(row) {
            problems.push(ScheduleProblem {
                kind: Kind::SessionRecord,
                id: row.meta.id.clone(),
                title: row.course_id.clone(),
                message: error.to_string(),
            });
        }
    }
    problems
}
