//! Quarters, civil dates and moments, in Japan's time. The academic calendar's
//! own bounds are `schedule::calendar`'s.
use crate::error::RuleError;
use std::{fmt, str::FromStr};

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct Term {
    pub year: i32,
    pub quarter: u8,
}

impl Term {
    pub fn parse(raw: &str) -> Result<Self, RuleError> {
        raw.parse()
    }

    pub fn next(self) -> Self {
        match self.quarter {
            4 => Self { year: self.year + 1, quarter: 1 },
            quarter => Self { quarter: quarter + 1, ..self },
        }
    }

    /// The quarter `date` falls in by month: April–May 1Q, June–September
    /// 2Q, October–November 3Q, December–March 4Q of the academic year that
    /// started in April. Approximate; the academic calendar sets the real
    /// bounds.
    pub fn by_month(date: NaiveDate) -> Self {
        let quarter = match date.month() {
            4 | 5 => 1,
            6..=9 => 2,
            10 | 11 => 3,
            _ => 4,
        };
        Self {
            year: date.year() - i32::from(date.month() < 4),
            quarter,
        }
    }
}

/// Today's date in Japan.
pub fn japan_today(now: DateTime<Utc>) -> NaiveDate {
    FixedOffset::east_opt(9 * 3600)
        .map(|offset| now.with_timezone(&offset).date_naive())
        .unwrap_or_else(|| now.date_naive())
}

impl FromStr for Term {
    type Err = RuleError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let invalid = || RuleError::InvalidInput("Invalid quarter.".into());
        let (year, quarter) = raw.split_once('-').ok_or_else(invalid)?;
        let year = year
            .parse::<i32>()
            .ok()
            .filter(|value| year.len() == 4 && (1000..=9999).contains(value))
            .ok_or_else(invalid)?;
        let quarter = quarter
            .strip_suffix('Q')
            .filter(|value| value.len() == 1)
            .and_then(|value| value.parse::<u8>().ok())
            .filter(|value| (1..=4).contains(value))
            .ok_or_else(invalid)?;
        Ok(Self { year, quarter })
    }
}

/// The quarters of a year, as offerings and terms name them.
pub const QUARTERS: [&str; 4] = ["1Q", "2Q", "3Q", "4Q"];

/// Where a quarter's name ("1Q" … "4Q") stands in [`QUARTERS`].
pub fn quarter_index(name: &str) -> Option<usize> {
    QUARTERS.iter().position(|quarter| *quarter == name)
}

impl Term {
    /// The terms of `year`'s four quarters, in order.
    pub fn year_terms(year: i32) -> impl Iterator<Item = String> {
        (1..=4).map(move |quarter| Self { year, quarter }.to_string())
    }
}

impl fmt::Display for Term {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}-{}Q", self.year, self.quarter)
    }
}

pub fn parse_civil_date(raw: &str) -> Result<NaiveDate, RuleError> {
    let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| RuleError::InvalidInput("Choose a valid date.".into()))?;
    if date.format("%Y-%m-%d").to_string() != raw {
        return Err(RuleError::InvalidInput("Choose a valid date.".into()));
    }
    Ok(date)
}

pub(crate) fn add_days(raw: &str, days: i64) -> Result<String, RuleError> {
    parse_civil_date(raw)?
        .checked_add_signed(Duration::days(days))
        .map(|date| date.to_string())
        .ok_or_else(|| RuleError::InvalidInput("Date is out of range.".into()))
}

pub(crate) fn tokyo_date(value: DateTime<FixedOffset>) -> String {
    FixedOffset::east_opt(9 * 60 * 60)
        .map(|jst| value.with_timezone(&jst).date_naive().to_string())
        .unwrap_or_else(|| value.date_naive().to_string())
}

pub(crate) fn weekday(raw: &str) -> Result<u8, RuleError> {
    Ok(parse_civil_date(raw)?.weekday().number_from_monday() as u8)
}

pub(crate) fn parse_timestamp(raw: &str) -> Result<DateTime<FixedOffset>, RuleError> {
    static RFC3339: std::sync::LazyLock<Result<regex::Regex, regex::Error>> =
        std::sync::LazyLock::new(|| {
            regex::Regex::new(
                r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$",
            )
        });
    let valid_shape = RFC3339
        .as_ref()
        .map_err(|error| RuleError::Compatibility(error.to_string()))?
        .is_match(raw);
    if !valid_shape {
        return Err(RuleError::InvalidInput("timestamp must be RFC 3339".into()));
    }
    DateTime::parse_from_rfc3339(raw)
        .map_err(|_| RuleError::InvalidInput("timestamp must be RFC 3339".into()))
}

pub(crate) fn jst() -> Result<FixedOffset, RuleError> {
    FixedOffset::east_opt(9 * 3600)
        .ok_or_else(|| RuleError::Compatibility("JST offset unavailable".into()))
}

pub(crate) fn at(date: &str, time: &str) -> Result<DateTime<FixedOffset>, RuleError> {
    let invalid = || RuleError::Compatibility("schedule contains an invalid time".into());
    NaiveDateTime::parse_from_str(&format!("{date}T{time}"), "%Y-%m-%dT%H:%M")
        .map_err(|_| invalid())?
        .and_local_timezone(jst()?)
        .single()
        .ok_or_else(invalid)
}

pub(crate) fn start_of_next_day(date: &str) -> Result<DateTime<FixedOffset>, RuleError> {
    let next = parse_civil_date(date)? + Duration::days(1);
    at(&next.to_string(), "00:00")
}
