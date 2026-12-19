//! What keeps a record from being saved: the checks a form asks for and every
//! writer makes again.
use crate::error::RuleError;
use crate::workspace::colors::is_hex_color;
use crate::workspace::contracts;
use crate::workspace::contracts::{
    AssignmentMark, CalendarException, Course, CourseOverride, IntensiveSchedule, Membership,
    PersonalEvent, PlanItem, ScheduleOverride, ScheduledTask, Subscription,
};
use crate::workspace::dates::parse_civil_date;
use crate::workspace::fields::HISTORY;
use crate::workspace::periods::validate_period_range;
use chrono::NaiveTime;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// What keeps a weekly event from being saved, the first that applies:
/// every shell's form asks (`WorkspaceQuery::EventCheck`) and saving checks
/// the same.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum EventProblem {
    /// The title is empty once trimmed.
    Title,
    /// No weekday, or one outside 1–7.
    Days,
    /// It does not end after it starts (`HH:MM`).
    Order,
    /// The colour is not `#rrggbb`.
    Color,
}

/// A weekly event's form as Core judges it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct EventCheck {
    /// `None` when the event can be saved.
    pub problem: Option<EventProblem>,
}

pub fn event_problem(
    title: &str,
    days: &[u8],
    start_time: &str,
    end_time: &str,
    color: Option<&str>,
) -> Option<EventProblem> {
    let clock = |time| chrono::NaiveTime::parse_from_str(time, "%H:%M").ok();
    if title.trim().is_empty() {
        Some(EventProblem::Title)
    } else if days.is_empty() || days.iter().any(|day| !(1..=7).contains(day)) {
        Some(EventProblem::Days)
    } else if !clock(start_time)
        .zip(clock(end_time))
        .is_some_and(|(start, end)| start < end)
    {
        Some(EventProblem::Order)
    } else if color.is_some_and(|color| !is_hex_color(color)) {
        Some(EventProblem::Color)
    } else {
        None
    }
}

/// What keeps a course meeting from being saved: every course form asks
/// (`WorkspaceQuery::CourseCheck`) and saving checks the same.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum MeetingProblem {
    /// A meeting without periods does not end after it starts (`HH:MM`).
    Times,
    /// Its periods do not count up by one, or leave the teaching periods.
    Periods,
}

/// A course's meetings as Core judges them: the first meeting that cannot
/// be saved, by its index, and why.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CourseCheck {
    pub problem: Option<MeetingProblem>,
    pub meeting: Option<u32>,
}

pub(crate) fn meeting_problem(meeting: &contracts::Meeting) -> Option<MeetingProblem> {
    let (Some(first), Some(last)) = (meeting.periods.first(), meeting.periods.last()) else {
        let clock = |time| NaiveTime::parse_from_str(time, "%H:%M").ok();
        let ordered = clock(&meeting.start_time)
            .zip(clock(&meeting.end_time))
            .is_some_and(|(start, end)| start < end);
        return (!ordered).then_some(MeetingProblem::Times);
    };
    let counts = meeting
        .periods
        .windows(2)
        .all(|pair| pair[1] == pair[0].saturating_add(1));
    (!counts || validate_period_range([*first, *last]).is_err()).then_some(MeetingProblem::Periods)
}

pub fn course_check(meetings: &[contracts::Meeting]) -> CourseCheck {
    meetings
        .iter()
        .enumerate()
        .find_map(|(index, meeting)| {
            Some(CourseCheck {
                problem: Some(meeting_problem(meeting)?),
                meeting: u32::try_from(index).ok(),
            })
        })
        .unwrap_or(CourseCheck {
            problem: None,
            meeting: None,
        })
}

pub(crate) fn validate_contract<T: DeserializeOwned>(
    table: &str,
    value: &Value,
) -> Result<(), RuleError> {
    serde_json::from_value::<T>(value.clone())
        .map(|_| ())
        .map_err(|error| RuleError::from(format!("{table} validation failed: {error}")))
}

/// Domain rules every local writer (workspace intents, MCP, scheduler) must
/// meet beyond the wire shape. Synced and imported rows are only shape-checked;
/// read models skip and report a stored record they cannot evaluate.
pub fn validate_local_record(table: &str, value: &Value) -> Result<(), RuleError> {
    let invalid = |error: &dyn std::fmt::Display| RuleError::from(format!("{table}: {error}"));
    match table {
        "manual_courses" => {
            let course = serde_json::from_value::<contracts::Course>(value.clone())
                .map_err(|error| invalid(&error))?;
            match course_check(&course.meetings).problem {
                None => {}
                Some(MeetingProblem::Times) => {
                    return Err(invalid(&"custom meeting times are invalid"))
                }
                Some(MeetingProblem::Periods) => return Err(invalid(
                    &"meeting periods must be a contiguous ascending range in the teaching periods",
                )),
            }
            Ok(())
        }
        "personal_events" => {
            let event = serde_json::from_value::<contracts::PersonalEvent>(value.clone())
                .map_err(|error| invalid(&error))?;
            match event_problem(
                &event.title,
                &event.days,
                &event.start_time,
                &event.end_time,
                event.color.as_deref(),
            ) {
                None => {}
                Some(EventProblem::Title) => return Err(invalid(&"title is required")),
                Some(EventProblem::Days) => return Err(invalid(&"days must be weekdays 1 to 7")),
                Some(EventProblem::Order) => {
                    return Err(invalid(&"the event must end after it starts"))
                }
                Some(EventProblem::Color) => return Err(invalid(&"color must be #rrggbb")),
            }
            Ok(())
        }
        // The timetable computes a day's clock from its periods: one it cannot
        // read would leave no timetable at all.
        "intensive_schedules" => {
            let schedule = serde_json::from_value::<contracts::IntensiveSchedule>(value.clone())
                .map_err(|error| invalid(&error))?;
            let date = |date: &str| parse_civil_date(date).map_err(|error| invalid(&error));
            let (from, to) = (date(&schedule.from)?, date(&schedule.to)?);
            if from > to {
                return Err(invalid(&"the dates must be in order"));
            }
            let days = schedule.days.unwrap_or_default();
            for day in &days {
                if !(from..=to).contains(&date(&day.date)?) {
                    return Err(invalid(&"a day is outside the schedule's dates"));
                }
            }
            for (first, last) in days
                .iter()
                .filter_map(|day| day.periods)
                .chain([schedule.periods])
            {
                validate_period_range([first, last]).map_err(|error| invalid(&error))?;
            }
            Ok(())
        }
        "schedule_overrides" => {
            serde_json::from_value::<contracts::ScheduleOverride>(value.clone())
                .map_err(|error| invalid(&error))?
                .validate()
                .map_err(|error| invalid(&error))
        }
        _ => Ok(()),
    }
}

/// `row` as its table's type has it, for the tables whose rows once carried
/// more: an older build kept a subscription's last fetch time and error on
/// it, which are this device's and never enter a backup or a new edit.
pub fn current_shape(table: &str, row: Value) -> Result<Value, RuleError> {
    if table != "subscriptions" {
        return Ok(row);
    }
    let history = row.get(HISTORY).cloned();
    let typed: Subscription = serde_json::from_value(row)
        .map_err(|error| RuleError::from(format!("{table} validation failed: {error}")))?;
    let mut row = serde_json::to_value(typed).map_err(RuleError::from)?;
    if row["deletedAt"].is_null() {
        if let Some(object) = row.as_object_mut() {
            object.remove("deletedAt");
        }
    }
    if let Some(history) = history {
        row[HISTORY] = history;
    }
    Ok(row)
}

pub fn validate_user_record(table: &str, value: &Value) -> Result<(), RuleError> {
    use crate::workspace::contracts::*;
    match table {
        "manual_courses" => validate_contract::<Course>(table, value),
        "manual_memberships" => validate_contract::<Membership>(table, value),
        "plan_items" => validate_contract::<PlanItem>(table, value),
        "personal_events" => validate_contract::<PersonalEvent>(table, value),
        "calendar_exceptions" => validate_contract::<CalendarException>(table, value),
        "assignment_marks" => validate_contract::<AssignmentMark>(table, value),
        "course_overrides" => validate_contract::<CourseOverride>(table, value),
        "intensive_schedules" => validate_contract::<IntensiveSchedule>(table, value),
        "schedule_overrides" => validate_contract::<ScheduleOverride>(table, value),
        "subscriptions" => validate_contract::<Subscription>(table, value),
        "scheduled_tasks" => validate_contract::<ScheduledTask>(table, value),
        _ => Err("table has no user-data contract".into()),
    }
}
