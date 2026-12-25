//! Stored records the timetable cannot place, which a day's blocks leave out
//! in silence.
use super::times::meeting_clock;
use crate::workspace::contracts::{
    Assignment, Course, IntensiveSchedule, Membership, PersonalEvent, PlanItem, ScheduleOverride,
};
use crate::workspace::periods::{clock_for_periods, teaching_periods};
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
/// them.
pub fn schedule_problems(workspace: &Value) -> Vec<ScheduleProblem> {
    use ScheduleProblemKind as Kind;
    let mut problems = Vec::new();
    let courses = readable::<Course>(workspace, Kind::Course, &mut problems);
    let intensive =
        readable::<IntensiveSchedule>(workspace, Kind::IntensiveSchedule, &mut problems);
    if let Ok(teaching_periods) = teaching_periods(workspace) {
        for schedule in intensive {
            let course = courses.iter().find(|row| row.meta.id == schedule.course_id);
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
        for course in courses {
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
    for ScheduleOverride { meta, change } in
        readable::<ScheduleOverride>(workspace, Kind::ScheduleOverride, &mut problems)
    {
        if let Err(error) = change.validate() {
            problems.push(ScheduleProblem {
                kind: Kind::ScheduleOverride,
                id: meta.id,
                title: change.title.unwrap_or_default(),
                message: error.to_string(),
            });
        }
    }
    for row in array(workspace, "sessionRecords")
        .iter()
        .filter(|row| visible(row))
    {
        if let Err(error) = crate::schedule::session_diff::record_from_row(row) {
            problems.push(ScheduleProblem {
                kind: Kind::SessionRecord,
                id: text_or_empty(row, "id").into(),
                title: text_or_empty(row, "courseId").into(),
                message: error.to_string(),
            });
        }
    }
    readable::<Assignment>(workspace, Kind::Assignment, &mut problems);
    readable::<PersonalEvent>(workspace, Kind::Event, &mut problems);
    readable::<Membership>(workspace, Kind::Placement, &mut problems);
    readable::<PlanItem>(workspace, Kind::Placement, &mut problems);
    problems
}

/// The visible rows of a type, as `rows::all` gives them. Those no rule can
/// read, which every screen leaves out, join the `problems`.
fn readable<T: Row>(
    workspace: &Value,
    kind: ScheduleProblemKind,
    problems: &mut Vec<ScheduleProblem>,
) -> Vec<T> {
    let rows = array(workspace, T::FIELD).iter();
    rows.filter(|row| visible(row))
        .filter_map(|row| {
            rows::read(row)
                .map_err(|error| {
                    problems.push(ScheduleProblem {
                        kind,
                        id: text_or_empty(row, "id").into(),
                        title: text_or_empty(row, "title").into(),
                        message: error.to_string(),
                    });
                })
                .ok()
        })
        .collect()
}
