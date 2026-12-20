//! When a stored row takes place: the weekdays it names, and the clock its
//! periods or its own times give.
use super::contracts::ScheduleIntensiveDay;
use crate::error::RuleError;
use crate::workspace::dates::parse_civil_date;
use crate::workspace::periods::{canonical_clock, clock_for_periods, TeachingPeriod};
use crate::workspace::records::{array, text_or_empty};
use chrono::Duration;
use serde_json::Value;

/// Whether a meeting or a weekly event takes place on `weekday`, 1 = Monday …
/// 7 = Sunday.
pub(super) fn meets_on(row: &Value, weekday: u8) -> bool {
    array(row, "days")
        .iter()
        .any(|day| day.as_u64() == Some(u64::from(weekday)))
}

/// Period-backed meetings follow the currently selected teaching table.
/// An empty period list is the stored representation of an explicit custom
/// clock and is returned unchanged.
pub(super) fn meeting_clock(
    meeting: &Value,
    teaching_periods: &[TeachingPeriod],
) -> Result<(String, String), RuleError> {
    let periods = array(meeting, "periods");
    if periods.is_empty() {
        return own_clock(meeting).ok_or_else(|| {
            RuleError::InvalidInput("Meeting start and end times are invalid.".into())
        });
    }
    let (start, end) = clock_for_periods(teaching_periods, unbroken_range(periods)?)?;
    Ok((start.into(), end.into()))
}

/// The row's own `startTime` and `endTime`, when they can be read and are in
/// order.
pub(super) fn own_clock(row: &Value) -> Option<(String, String)> {
    let start = canonical_clock(text_or_empty(row, "startTime"))?;
    let end = canonical_clock(text_or_empty(row, "endTime"))?;
    (start < end).then_some((start, end))
}

/// The first and last of a meeting's periods, which follow one another.
fn unbroken_range(periods: &[Value]) -> Result<[u8; 2], RuleError> {
    let invalid = || RuleError::InvalidInput("Meeting periods are invalid.".into());
    let mut range: Option<[u8; 2]> = None;
    for value in periods {
        let period = value
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())
            .ok_or_else(invalid)?;
        range = Some(match range {
            None => [period, period],
            Some([first, last]) if period == last.saturating_add(1) => [first, period],
            Some(_) => {
                return Err(RuleError::InvalidInput(
                    "Meeting periods must be a contiguous ascending range.".into(),
                ))
            }
        });
    }
    range.ok_or_else(invalid)
}

/// The `[first, last]` period pair a change or an intensive day gives, none
/// where it gives no periods. Values outside `u8` are rejected, not wrapped.
pub(super) fn period_pair(row: &Value) -> Result<Option<[u8; 2]>, RuleError> {
    let Some(value) = row.get("periods").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let period = |value: &Value| u8::try_from(value.as_u64()?).ok();
    let pair = match value.as_array().map(Vec::as_slice) {
        Some([first, last]) => period(first).zip(period(last)),
        _ => None,
    };
    let (first, last) = pair.ok_or_else(|| {
        RuleError::InvalidInput("Choose periods from 1 to 12 in ascending order.".into())
    })?;
    Ok(Some([first, last]))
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
