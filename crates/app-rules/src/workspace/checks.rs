//! What keeps a record from being saved: the checks a form asks for and every
//! writer makes again.
use crate::error::RuleError;
use crate::workspace::colors::is_hex_color;
use crate::workspace::contracts;
use crate::workspace::dates::parse_civil_date;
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

pub(crate) fn event_problem(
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
    match meeting.period_range() {
        Ok(None) => {
            let clock = |time| NaiveTime::parse_from_str(time, "%H:%M").ok();
            let ordered = clock(&meeting.start_time)
                .zip(clock(&meeting.end_time))
                .is_some_and(|(start, end)| start < end);
            (!ordered).then_some(MeetingProblem::Times)
        }
        Ok(Some(range)) if validate_period_range(range).is_ok() => None,
        _ => Some(MeetingProblem::Periods),
    }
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
        "session_records" => value
            .get("courseId")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .map(|_| ())
            .ok_or_else(|| invalid(&"a session record names its course")),
        "schedule_overrides" => serde_json::from_value::<contracts::ScheduleChange>(value.clone())
            .map_err(|error| invalid(&error))?
            .validate()
            .map_err(|error| invalid(&error)),
        _ => Ok(()),
    }
}

/// The fetch state older builds kept on a subscription is this device's,
/// and a subscription has no writer `source`.
const SUBSCRIPTION_DEVICE_FIELDS: &[&str] = &[
    "dataUrl",
    "indexHash",
    "remoteHash",
    "sourceTs",
    "fetchedAt",
    "lastError",
    "source",
];

pub fn current_shape(table: &str, mut row: Value) -> Value {
    if let Some(object) = row.as_object_mut().filter(|_| table == "subscriptions") {
        for field in SUBSCRIPTION_DEVICE_FIELDS {
            object.remove(*field);
        }
    }
    row
}

pub fn validate_user_record(table: &str, value: &Value) -> Result<(), RuleError> {
    contract_shape(table, value).map(|_| ())
}

pub(crate) fn read_as<T: DeserializeOwned + serde::Serialize>(
    name: &str,
    value: &Value,
) -> Result<Value, RuleError> {
    let typed = serde_json::from_value::<T>(value.clone())
        .map_err(|error| RuleError::from(format!("{name} validation failed: {error}")))?;
    serde_json::to_value(typed).map_err(RuleError::from)
}

pub(crate) fn contract_shape(table: &str, value: &Value) -> Result<Value, RuleError> {
    use crate::workspace::contracts::*;
    match table {
        "manual_courses" => read_as::<Course>(table, value),
        "manual_memberships" => read_as::<Membership>(table, value),
        "plan_items" => read_as::<PlanItem>(table, value),
        "personal_events" => read_as::<PersonalEvent>(table, value),
        "calendar_exceptions" => read_as::<CalendarException>(table, value),
        "assignment_marks" => read_as::<AssignmentMark>(table, value),
        "course_overrides" => read_as::<CourseOverride>(table, value),
        "intensive_schedules" => read_as::<IntensiveSchedule>(table, value),
        "schedule_overrides" => read_as::<ScheduleOverride>(table, value),
        "session_records" => read_as::<SessionRecord>(table, value),
        "subscriptions" => read_as::<Subscription>(table, value),
        "scheduled_tasks" => read_as::<ScheduledTask>(table, value),
        _ => Err("table has no user-data contract".into()),
    }
}
