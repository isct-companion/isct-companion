//! What a new weekly event starts as, on every shell: the day it is added
//! for, the times of the teaching periods it is added at, and the quarter
//! that day falls in.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use chrono::Datelike;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

use super::{parse_civil_date, text, timing::teaching_periods, ScheduleError};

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
