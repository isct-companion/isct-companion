//! When a stored record takes place: the clock its periods or its own times
//! give.
use super::contracts::ScheduleIntensiveDay;
use crate::error::RuleError;
use crate::workspace::contracts::Meeting;
use crate::workspace::dates::parse_civil_date;
use crate::workspace::periods::{canonical_clock, clock_for_periods, TeachingPeriod};
use chrono::Duration;

/// Period-backed meetings follow the currently selected teaching table.
/// An empty period list is the stored representation of an explicit custom
/// clock and is returned unchanged.
pub(super) fn meeting_clock(
    meeting: &Meeting,
    teaching_periods: &[TeachingPeriod],
) -> Result<(String, String), RuleError> {
    let Some(range) = meeting.period_range()? else {
        return own_clock(&meeting.start_time, &meeting.end_time).ok_or_else(|| {
            RuleError::InvalidInput("Meeting start and end times are invalid.".into())
        });
    };
    let (start, end) = clock_for_periods(teaching_periods, range)?;
    Ok((start.into(), end.into()))
}

/// A record's own `start` and `end`, when they can be read and are in order.
pub(super) fn own_clock(start: &str, end: &str) -> Option<(String, String)> {
    let (start, end) = (canonical_clock(start)?, canonical_clock(end)?);
    (start < end).then_some((start, end))
}

pub(crate) fn intensive_days(
    teaching_periods: &[TeachingPeriod],
    from: &str,
    to: &str,
    periods: [u8; 2],
) -> Result<Vec<ScheduleIntensiveDay>, RuleError> {
    clock_for_periods(teaching_periods, periods)?;
    let start = parse_civil_date(from)?;
    let end = parse_civil_date(to)?;
    let days = (end - start).num_days();
    if !(0..=366).contains(&days) {
        return Err(RuleError::InvalidInput(
            "Choose a valid intensive-course date range.".into(),
        ));
    }
    Ok((0..=days)
        .map(|offset| ScheduleIntensiveDay {
            date: (start + Duration::days(offset)).to_string(),
            periods,
        })
        .collect())
}
