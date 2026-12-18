//! What a weekly event's form opens with, on every shell: for a new event
//! the day it is added for, the times of the teaching periods it is added
//! at and the quarter that day falls in; for a stored one what it holds.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use chrono::Datelike;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

use super::{parse_civil_date, text, timing::teaching_periods, visible_by_id, ScheduleError};
use crate::workspace::EditedRow;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct NewEventDraft {
    /// The quarter `date` falls in, else the workspace's current one.
    pub term_id: Option<String>,
    /// 1 = Monday … 7 = Sunday.
    pub days: Vec<u8>,
    pub start_time: String,
    pub end_time: String,
}

/// A stored weekly event as its form opens on it, with the row a save or a
/// delete names (`WorkspaceIntent::SaveEvent`'s `editing`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct EventDraft {
    pub editing: EditedRow,
    pub term_id: String,
    pub title: String,
    pub room: String,
    /// 1 = Monday … 7 = Sunday.
    pub days: Vec<u8>,
    pub start_time: String,
    pub end_time: String,
    /// The colour it keeps when saved again.
    pub color: String,
}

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
    } else if color.is_some_and(|color| !super::is_hex_color(color)) {
        Some(EventProblem::Color)
    } else {
        None
    }
}

/// The period a new event starts at when no cell chose one: 5限, the
/// afternoon's first block.
const AFTERNOON: u8 = 5;

/// A new event on `date` (a civil date), on `weekday` when a timetable
/// column without dates names one, at `periods` when a cell chose them.
pub(super) fn new_event_draft(
    workspace: &Value,
    date: &str,
    weekday: Option<u8>,
    periods: Option<[u8; 2]>,
) -> Result<NewEventDraft, ScheduleError> {
    let day = parse_civil_date(date)?;
    let weekday = match weekday {
        Some(weekday @ 1..=7) => weekday,
        Some(other) => {
            return Err(ScheduleError::InvalidInput(format!(
                "Weekday {other} is not 1–7."
            )))
        }
        None => day.weekday().number_from_monday() as u8,
    };
    let table = teaching_periods(workspace)?;
    let holding = |period: u8| {
        table
            .iter()
            .find(|block| block.periods[0] <= period && period <= block.periods[1])
    };
    // A cell runs from its first period's start to its last period's end; a
    // table without 5–6限 starts the event at its first block.
    let (start, end) = match periods {
        Some([from, to]) => (holding(from), holding(to)),
        None => {
            let block = holding(AFTERNOON).or(table.first());
            (block, block)
        }
    };
    let (Some(start), Some(end)) = (start, end) else {
        return Err(ScheduleError::InvalidInput(format!(
            "Periods {periods:?} are not in the teaching periods."
        )));
    };
    let (start_time, end_time) = (start.start_time.clone(), end.end_time.clone());
    Ok(NewEventDraft {
        term_id: crate::data::current_term_for(workspace, day)
            .or_else(|| text(workspace, "currentTerm").map(str::to_owned)),
        days: vec![weekday],
        start_time,
        end_time,
    })
}

/// The weekly event `id` as its form opens on it.
pub(super) fn event_draft(workspace: &Value, id: &str) -> Result<EventDraft, ScheduleError> {
    let event = visible_by_id(workspace, "events", id)
        .ok_or_else(|| ScheduleError::InvalidInput(format!("Event {id} is no longer there.")))?;
    let field = |name| text(event, name).unwrap_or_default().to_owned();
    Ok(EventDraft {
        editing: EditedRow {
            id: id.into(),
            version: field("editVersion"),
        },
        term_id: field("termId"),
        title: field("title"),
        room: field("room"),
        days: event
            .get("days")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|day| u8::try_from(day.as_u64()?).ok())
            .collect(),
        start_time: field("startTime"),
        end_time: field("endTime"),
        color: super::event_color(event),
    })
}
