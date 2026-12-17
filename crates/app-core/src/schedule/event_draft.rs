//! What a new weekly event starts as, on every shell: the day it is added
//! for, the times of the teaching periods it is added at, and the quarter
//! that day falls in.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use chrono::Datelike;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

use super::calendar::{academic_year_of, quarter_range};
use super::{parse_civil_date, text, timing::teaching_periods, ScheduleError};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct NewEventDraft {
    /// The quarter `date` falls in, or between quarters the one that starts
    /// next.
    pub term_id: Option<String>,
    /// 1 = Monday … 7 = Sunday.
    pub days: Vec<u8>,
    pub start_time: String,
    pub end_time: String,
}

/// A stored weekly event as its form opens on it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct EventForm {
    pub term_id: String,
    pub title: String,
    pub room: String,
    /// 1 = Monday … 7 = Sunday.
    pub days: Vec<u8>,
    pub start_time: String,
    pub end_time: String,
}

pub(super) fn event_form(
    workspace: &Value,
    event_id: &str,
) -> Result<Option<EventForm>, ScheduleError> {
    super::visible_by_id(workspace, "events", event_id)
        .map(|row| {
            EventForm::deserialize(row)
                .map_err(|error| ScheduleError::InvalidInput(error.to_string()))
        })
        .transpose()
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

/// The first quarter not over on `date`: the one it falls in, or between
/// quarters the next. None when the calendar knows no quarter around it.
fn event_term(workspace: &Value, date: &str) -> Result<Option<String>, ScheduleError> {
    let year = academic_year_of(date)?;
    let mut over = false;
    for (year, quarter) in (1..=4)
        .map(|quarter| (year, quarter))
        .chain([(year + 1, 1)])
    {
        let term = format!("{year}-{quarter}Q");
        match quarter_range(workspace, &term)? {
            Some(range) if date <= range.to.as_str() => return Ok(Some(term)),
            Some(_) => over = true,
            // Not published yet, but next after one that is over.
            None if over => return Ok(Some(term)),
            None => {}
        }
    }
    Ok(None)
}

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
        term_id: match event_term(workspace, date)? {
            Some(term) => Some(term),
            None => crate::data::current_term_for(workspace, day)
                .or_else(|| text(workspace, "currentTerm").map(str::to_owned)),
        },
        days: vec![weekday],
        start_time,
        end_time,
    })
}
