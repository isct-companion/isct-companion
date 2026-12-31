//! Where clock times sit on a timetable, the same on every shell.
use crate::error::RuleError;
use crate::schedule::occurrence::Occurrence;
use crate::workspace::periods::{validate_teaching_periods, TeachingPeriod};
use chrono::{NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// A gap this long between two blocks (lunch) keeps a band of its own; a
/// shorter break folds into the rule between two rows.
const BREAK_BAND_MINUTES: u32 = 30;
/// The lunch band's height, in period rows.
const BREAK_BAND_ROWS: f64 = 0.5;

/// Where times sit on a timetable whose period rows all have one height, so
/// desktop and mobile place classes, empty-slot selections and the now line
/// the same way. Offsets are in period rows from the first period's start.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TimetableAxis {
    /// Height of the whole axis in rows.
    pub length: f64,
    /// Clock times and their offsets, ascending; a time between two stops
    /// interpolates linearly, one outside them clamps to the nearest end.
    pub stops: Vec<AxisStop>,
    /// Teaching blocks and break bands, top to bottom.
    pub rows: Vec<AxisRow>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AxisStop {
    /// Minutes since midnight.
    pub minutes: u32,
    pub offset: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AxisRow {
    /// The block's periods; absent for a break band.
    pub periods: Option<[u8; 2]>,
    pub start_time: String,
    pub end_time: String,
    pub top: f64,
    pub bottom: f64,
}

fn clock_minutes(raw: &str) -> Result<u32, RuleError> {
    let time = NaiveTime::parse_from_str(raw, "%H:%M")
        .map_err(|_| RuleError::InvalidInput(format!("Invalid clock time: {raw}")))?;
    Ok(time.hour() * 60 + time.minute())
}

pub(crate) fn axis_for_occurrences<'a>(
    periods: &[TeachingPeriod],
    blocks: impl Iterator<Item = &'a Occurrence>,
) -> Result<TimetableAxis, RuleError> {
    let mut earliest: Option<(u32, &str)> = None;
    let mut latest: Option<(u32, &str)> = None;
    for block in blocks {
        let start = block.start_time.as_str();
        let end = block.end_time.as_str();
        let start_minutes = clock_minutes(start)?;
        let end_minutes = clock_minutes(end)?;
        if earliest.is_none_or(|(minutes, _)| start_minutes < minutes) {
            earliest = Some((start_minutes, start));
        }
        if latest.is_none_or(|(minutes, _)| end_minutes > minutes) {
            latest = Some((end_minutes, end));
        }
    }
    timetable_axis(periods, earliest.map(|(_, at)| at), latest.map(|(_, at)| at))
}

/// Every period is one row; a block of two periods is two rows. A class
/// outside the teaching day (`earliest`, `latest`: the week's first start and
/// last end) widens the axis at the first or last block's pace instead of
/// being cut off.
pub(crate) fn timetable_axis(
    periods: &[TeachingPeriod],
    earliest: Option<&str>,
    latest: Option<&str>,
) -> Result<TimetableAxis, RuleError> {
    validate_teaching_periods(periods)?;
    let mut axis = teaching_axis(periods)?;
    if let (Some(earliest), Some(first)) = (earliest, periods.first()) {
        axis.start_at(clock_minutes(earliest)?, first)?;
    }
    if let (Some(latest), Some(last)) = (latest, periods.last()) {
        axis.end_at(clock_minutes(latest)?, last)?;
    }
    Ok(axis)
}

/// The axis of the teaching day alone.
fn teaching_axis(periods: &[TeachingPeriod]) -> Result<TimetableAxis, RuleError> {
    let mut axis = TimetableAxis {
        length: 0.0,
        stops: Vec::new(),
        rows: Vec::new(),
    };
    let mut previous: Option<&TeachingPeriod> = None;
    for block in periods {
        let (start, end) = (clock_minutes(&block.start_time)?, clock_minutes(&block.end_time)?);
        if let Some(previous) = previous {
            if start - clock_minutes(&previous.end_time)? >= BREAK_BAND_MINUTES {
                axis.add_row(None, &previous.end_time, &block.start_time, BREAK_BAND_ROWS);
            }
        }
        let top = axis.length;
        axis.add_row(Some(block.periods), &block.start_time, &block.end_time, height(block));
        axis.stops.push(AxisStop { minutes: start, offset: top });
        axis.stops.push(AxisStop {
            minutes: end,
            offset: axis.length,
        });
        previous = Some(block);
    }
    Ok(axis)
}

/// The rows a teaching block takes.
fn height(block: &TeachingPeriod) -> f64 {
    f64::from(block.periods[1].saturating_sub(block.periods[0]) + 1)
}

/// How many minutes a row of `block` stands for.
fn pace(block: &TeachingPeriod) -> Result<f64, RuleError> {
    let minutes = clock_minutes(&block.end_time)? - clock_minutes(&block.start_time)?;
    Ok(f64::from(minutes.max(1)) / height(block))
}

impl TimetableAxis {
    fn add_row(&mut self, periods: Option<[u8; 2]>, start: &str, end: &str, height: f64) {
        let top = self.length;
        self.length += height;
        self.rows.push(AxisRow {
            periods,
            start_time: start.into(),
            end_time: end.into(),
            top,
            bottom: self.length,
        });
    }

    /// Moves everything down for a class that starts before the `first` block.
    fn start_at(&mut self, minutes: u32, first: &TeachingPeriod) -> Result<(), RuleError> {
        let start = clock_minutes(&first.start_time)?;
        if minutes >= start {
            return Ok(());
        }
        let lead = f64::from(start - minutes) / pace(first)?;
        for stop in &mut self.stops {
            stop.offset += lead;
        }
        for row in &mut self.rows {
            row.top += lead;
            row.bottom += lead;
        }
        self.stops.insert(0, AxisStop { minutes, offset: 0.0 });
        self.length += lead;
        Ok(())
    }

    /// Adds room below for a class that ends after the `last` block.
    fn end_at(&mut self, minutes: u32, last: &TeachingPeriod) -> Result<(), RuleError> {
        let end = clock_minutes(&last.end_time)?;
        if minutes > end {
            self.length += f64::from(minutes - end) / pace(last)?;
            self.stops.push(AxisStop { minutes, offset: self.length });
        }
        Ok(())
    }

    /// The offset of a clock time (minutes since midnight).
    pub fn offset(&self, minutes: u32) -> f64 {
        let (Some(first), Some(last)) = (self.stops.first(), self.stops.last()) else {
            return 0.0;
        };
        if minutes <= first.minutes {
            return first.offset;
        }
        if minutes >= last.minutes {
            return last.offset;
        }
        self.stops
            .windows(2)
            .find(|pair| minutes <= pair[1].minutes)
            .map_or(last.offset, |pair| {
                let span = f64::from(pair[1].minutes - pair[0].minutes).max(1.0);
                pair[0].offset
                    + (pair[1].offset - pair[0].offset) * f64::from(minutes - pair[0].minutes)
                        / span
            })
    }
}
