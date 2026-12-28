//! The academic calendar: what a day, a quarter and an academic year are, by
//! the school's published days and the person's own.
use crate::error::RuleError;
use crate::text::locale::{pick, ContentLanguage};
use crate::workspace::dates::{add_days, parse_civil_date, Term};
use crate::workspace::records::{array, text, visible};
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[cfg(feature = "ts")]
use ts_rs::TS;

use chrono::{Datelike, Duration, NaiveDate};

const QUARTERS: [&str; 4] = ["1Q", "2Q", "3Q", "4Q"];
const DAY_TYPES: [&str; 4] = ["holiday", "no-class", "replacement", "break"];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TeachingRange {
    pub start: String,
    pub end: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct QuarterRange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teaching_ranges: Option<Vec<TeachingRange>>,
    /// The official final-exam and make-up period inside the quarter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub exam_ranges: Option<Vec<TeachingRange>>,
    pub from: String,
    pub to: String,
}

impl QuarterRange {
    pub(crate) fn contains(&self, date: &str) -> bool {
        (self.from.as_str()..=self.to.as_str()).contains(&date)
    }

    pub(crate) fn outside_teaching(&self, date: &str) -> bool {
        self.teaching_ranges.as_ref().is_some_and(|ranges| {
            !ranges
                .iter()
                .any(|range| (range.start.as_str()..=range.end.as_str()).contains(&date))
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CalendarDayView {
    pub date: String,
    #[serde(rename = "type")]
    pub day_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement_day: Option<u8>,
    pub label: String,
    pub origin: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "unknown | null"))]
    pub official: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "unknown | null"))]
    pub exception: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct QuarterView {
    pub quarter: String,
    pub from: String,
    pub to: String,
    pub origin: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AcademicYearCalendar {
    pub year: i32,
    pub quarters: Vec<QuarterView>,
    pub days: Vec<CalendarDayView>,
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub important_dates: Vec<Value>,
    pub published: bool,
}

/// One week of an academic year as the timetable's time picker lists it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TimetableWeek {
    /// The Monday that names the week.
    pub monday: String,
    /// The quarter this week belongs to (`2026-3Q`); absent between quarters.
    pub term: Option<String>,
    /// The quarter's calendar week, counted as Today counts it.
    pub week: Option<u32>,
    /// A weekday of this week falls in the quarter's exam period.
    pub exams: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TimetableQuarter {
    pub term: String,
    /// The Monday of the first teaching week: where jumping to the quarter
    /// lands, to show someone that quarter's courses.
    pub first_week: String,
}

/// The weeks of one academic year (April to March) with their quarters, for
/// a dated timetable that still says which quarter it is showing.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TimetableYear {
    pub year: i32,
    /// Quarters whose dates are known, in order.
    pub quarters: Vec<TimetableQuarter>,
    pub weeks: Vec<TimetableWeek>,
}

fn monday_of(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

/// Calendar weeks of a quarter: the week holding its first day is week 1.
pub(crate) fn teaching_week(range: &QuarterRange, date: NaiveDate) -> Option<u32> {
    let from = parse_civil_date(&range.from).ok()?;
    let to = parse_civil_date(&range.to).ok()?;
    (from..=to)
        .contains(&date)
        .then(|| ((date - monday_of(from)).num_days() / 7 + 1) as u32)
}

pub(crate) fn timetable_year(workspace: &Value, year: i32) -> Result<TimetableYear, RuleError> {
    if !(1900..=9998).contains(&year) {
        return Err(RuleError::InvalidInput("Invalid academic year.".into()));
    }
    let mut quarters = Vec::new();
    let mut ranges = Vec::new();
    for quarter in 1..=4 {
        let term = format!("{year}-{quarter}Q");
        let Some(range) = quarter_range(workspace, &term)? else {
            continue;
        };
        let first = range
            .teaching_ranges
            .as_ref()
            .and_then(|rows| rows.first())
            .map_or(range.from.as_str(), |row| row.start.as_str());
        quarters.push(TimetableQuarter {
            term: term.clone(),
            first_week: monday_of(parse_civil_date(first)?).to_string(),
        });
        ranges.push((term, range));
    }
    let invalid = || RuleError::InvalidInput("Invalid academic year.".into());
    let first = NaiveDate::from_ymd_opt(year, 4, 1).ok_or_else(invalid)?;
    let last = NaiveDate::from_ymd_opt(year + 1, 3, 31).ok_or_else(invalid)?;
    let mut weeks = Vec::new();
    let mut monday = monday_of(first);
    while monday <= last {
        let weekdays: Vec<_> = (0..5)
            .map(|offset| monday + Duration::days(offset))
            .collect();
        // A week the next quarter starts in (often a Thursday or a
        // Saturday) is that quarter's week 1, even when the previous
        // quarter's last days fall in it: the latest day decides, the same
        // count Today shows from the start day on.
        let found = (0..7).rev().find_map(|offset| {
            let day = monday + Duration::days(offset);
            ranges
                .iter()
                .find_map(|(term, range)| teaching_week(range, day).map(|week| (term, week)))
        });
        // The previous quarter's exams can fall in the week the next one
        // starts in, so every quarter's exam days count.
        let exams = ranges.iter().any(|(_, range)| {
            range.exam_ranges.iter().flatten().any(|exam| {
                let (Ok(start), Ok(end)) =
                    (parse_civil_date(&exam.start), parse_civil_date(&exam.end))
                else {
                    return false;
                };
                weekdays.iter().any(|day| (start..=end).contains(day))
            })
        });
        weeks.push(TimetableWeek {
            monday: monday.to_string(),
            term: found.map(|(term, _)| term.clone()),
            week: found.map(|(_, week)| week),
            exams,
        });
        monday += Duration::days(7);
    }
    Ok(TimetableYear {
        year,
        quarters,
        weeks,
    })
}

/// The exception or official calendar row for `date`, its label in the
/// content language.
pub(crate) fn calendar_state(workspace: &Value, date: &str) -> Option<Value> {
    let language = ContentLanguage::of(workspace);
    if let Some(exception) = array(workspace, "exceptions")
        .iter()
        .find(|row| visible(row) && text(row, "date") == Some(date))
    {
        return Some(shown_label(exception, language));
    }
    let mut row = array(workspace, "academicCalendar")
        .iter()
        .find(|row| {
            visible(row)
                && text(row, "date") == Some(date)
                && text(row, "type").is_some_and(|kind| DAY_TYPES.contains(&kind))
        })?
        .clone();
    row["label"] = official_label(&row, language).unwrap_or_default().into();
    Some(row)
}

/// The label an official calendar row shows. A replacement day's is made
/// from its structured `replacementDay`, so it reads in the content language
/// although Isct-Data words it in Japanese only; any other row keeps its
/// published label, in the other language when this one is missing. A
/// personal exception keeps the label the person typed (`shown_label`).
fn official_label(row: &Value, language: ContentLanguage) -> Option<String> {
    let weekday = (text(row, "type") == Some("replacement"))
        .then(|| row.get("replacementDay").and_then(Value::as_u64))
        .flatten()
        .and_then(|day| usize::try_from(day).ok())
        .filter(|day| (1..=7).contains(day));
    if let Some(day) = weekday {
        return Some(match language {
            ContentLanguage::Ja => {
                format!(
                    "{}曜日の授業",
                    ["月", "火", "水", "木", "金", "土", "日"][day - 1]
                )
            }
            ContentLanguage::En => format!(
                "{} timetable",
                [
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday",
                    "Sunday"
                ][day - 1]
            ),
        });
    }
    pick(row.get("label"), language).map(str::to_owned)
}

/// A calendar row as a read model shows it: `label` in `language`, empty
/// when the row has none.
pub(crate) fn shown_label(row: &Value, language: ContentLanguage) -> Value {
    let mut row = row.clone();
    let label = pick(row.get("label"), language)
        .unwrap_or_default()
        .to_owned();
    row["label"] = label.into();
    row
}

pub(crate) fn quarter_range(
    workspace: &Value,
    term: &str,
) -> Result<Option<QuarterRange>, RuleError> {
    let term = Term::parse(term)?;
    let quarter = format!("{}Q", term.quarter);
    let next = term.next();
    let configured_year = profile_year(workspace, term.year);
    let next_profile = profile_year(workspace, next.year);
    let configured_start = configured_year
        .and_then(|row| row.get("quarterStarts"))
        .and_then(|starts| text(starts, &quarter))
        .filter(|raw| parse_civil_date(raw).is_ok());
    let next_quarter = format!("{}Q", next.quarter);
    let configured_next = next_profile
        .and_then(|row| row.get("quarterStarts"))
        .and_then(|starts| text(starts, &next_quarter))
        .filter(|raw| parse_civil_date(raw).is_ok());
    let start = boundary(workspace, term.year, &quarter, "quarter-start");
    let end = boundary(workspace, term.year, &quarter, "quarter-end");
    let next_start = boundary(workspace, next.year, &next_quarter, "quarter-start");
    let from = configured_start.or(start);
    // The person sets only starts. The official end stands while it falls
    // inside the quarter, so a break after it does not become term time.
    let official_end = end.filter(|end| {
        configured_next.is_none_or(|next| *end < next) && from.is_none_or(|from| from <= *end)
    });
    let to = if let Some(value) = official_end {
        Some(value.into())
    } else if let Some(value) = configured_next {
        Some(add_days(value, -1)?)
    } else if let Some(value) = end {
        Some(value.into())
    } else if let Some(value) = next_start {
        Some(add_days(value, -1)?)
    } else {
        None
    };
    let (Some(from), Some(to)) = (from, to) else {
        return Ok(None);
    };
    let canonical_id = format!("calendar:{}:quarter-start:{quarter}", term.year);
    let quarter_start = array(workspace, "academicCalendar")
        .iter()
        .find(|row| visible(row) && text(row, "id") == Some(canonical_id.as_str()));
    let ranges = |field: &str| {
        quarter_start
            .and_then(|row| row.get(field))
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        Some(TeachingRange {
                            start: text(row, "start")?.into(),
                            end: text(row, "end")?.into(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
    };
    Ok(Some(QuarterRange {
        teaching_ranges: ranges("teachingRanges"),
        exam_ranges: ranges("examRanges"),
        from: from.into(),
        to,
    }))
}

fn profile_year(workspace: &Value, year: i32) -> Option<&Value> {
    workspace
        .pointer("/academicProfile/years")
        .and_then(Value::as_array)?
        .iter()
        .find(|row| row.get("academicYear").and_then(Value::as_i64) == Some(i64::from(year)))
}

fn boundary<'a>(workspace: &'a Value, year: i32, quarter: &str, kind: &str) -> Option<&'a str> {
    let exact = format!("calendar:{year}:{kind}:{quarter}");
    let prefix = format!("calendar:{year}:");
    array(workspace, "academicCalendar")
        .iter()
        .find(|row| {
            visible(row)
                && text(row, "type") == Some(kind)
                && (row.get("academicYear").and_then(Value::as_i64) == Some(i64::from(year))
                    || text(row, "id").is_some_and(|id| id.starts_with(&prefix)))
                && (text(row, "quarter") == Some(quarter)
                    || text(row, "id") == Some(exact.as_str()))
        })
        .and_then(|row| text(row, "date"))
        .filter(|date| parse_civil_date(date).is_ok())
}

pub(crate) fn academic_year_of(date: &str) -> Result<i32, RuleError> {
    let date = parse_civil_date(date)?;
    Ok(if date.month() >= 4 {
        date.year()
    } else {
        date.year() - 1
    })
}

pub fn academic_year_calendar(
    workspace: &Value,
    year: i32,
) -> Result<AcademicYearCalendar, RuleError> {
    if !(1900..=9999).contains(&year) {
        return Err(RuleError::InvalidInput("Invalid academic year.".into()));
    }
    let language = ContentLanguage::of(workspace);
    let official_rows: Vec<_> = array(workspace, "academicCalendar")
        .iter()
        .filter(|row| {
            visible(row)
                && row
                    .get("academicYear")
                    .and_then(Value::as_i64)
                    .map(|value| value as i32)
                    .or_else(|| text(row, "date").and_then(|date| academic_year_of(date).ok()))
                    == Some(year)
        })
        .collect();
    let official: BTreeMap<_, _> = official_rows
        .iter()
        .filter(|row| text(row, "type").is_some_and(|kind| DAY_TYPES.contains(&kind)))
        .filter_map(|row| {
            let date = text(row, "date")?;
            Some((
                date.to_owned(),
                json!({
                    "type": text(row, "type")?,
                    "replacementDay": row.get("replacementDay").cloned().unwrap_or(Value::Null),
                    "label": official_label(row, language).unwrap_or_else(|| date.to_owned()),
                }),
            ))
        })
        .collect();
    let mut days = Vec::new();
    let mut changed = HashSet::new();
    for exception in array(workspace, "exceptions")
        .iter()
        .filter(|row| visible(row) && text(row, "date").is_some_and(|date| in_year(date, year)))
    {
        let date = text(exception, "date").unwrap_or_default().to_owned();
        let published = official.get(&date).cloned();
        changed.insert(date.clone());
        days.push(CalendarDayView {
            date,
            day_type: text(exception, "type").unwrap_or_default().into(),
            replacement_day: exception
                .get("replacementDay")
                .and_then(Value::as_u64)
                .map(|v| v as u8),
            label: text(exception, "label").unwrap_or_default().into(),
            origin: if published.is_some() {
                "changed"
            } else {
                "own"
            }
            .into(),
            official: published,
            exception: Some(exception.clone()),
        });
    }
    for (date, row) in official {
        if changed.contains(&date) {
            continue;
        }
        days.push(CalendarDayView {
            date,
            day_type: text(&row, "type").unwrap_or_default().into(),
            replacement_day: row
                .get("replacementDay")
                .and_then(Value::as_u64)
                .map(|v| v as u8),
            label: text(&row, "label").unwrap_or_default().into(),
            origin: "official".into(),
            official: None,
            exception: None,
        });
    }
    days.sort_by(|left, right| left.date.cmp(&right.date));
    let configured: HashMap<_, _> = profile_year(workspace, year)
        .and_then(|row| row.get("quarterStarts"))
        .and_then(Value::as_object)
        .map(|values| {
            values
                .iter()
                .filter_map(|(k, v)| Some((k.as_str(), v.as_str()?)))
                .collect()
        })
        .unwrap_or_default();
    let mut quarters = Vec::new();
    for quarter in QUARTERS {
        if let Some(range) = quarter_range(workspace, &format!("{year}-{quarter}"))? {
            quarters.push(QuarterView {
                quarter: quarter.into(),
                origin: if configured.get(quarter).copied() == Some(range.from.as_str()) {
                    "own"
                } else {
                    "official"
                }
                .into(),
                from: range.from,
                to: range.to,
            });
        }
    }
    let mut important_dates: Vec<_> = array(workspace, "importantDates")
        .iter()
        .filter(|row| {
            visible(row) && row.get("academicYear").and_then(Value::as_i64) == Some(i64::from(year))
        })
        .map(|row| shown_label(row, language))
        .collect();
    important_dates.sort_by(|a, b| text(a, "startDate").cmp(&text(b, "startDate")));
    Ok(AcademicYearCalendar {
        year,
        quarters,
        days,
        important_dates,
        published: !official_rows.is_empty(),
    })
}

fn in_year(date: &str, year: i32) -> bool {
    date >= format!("{year}-04-01").as_str() && date <= format!("{}-03-31", year + 1).as_str()
}

/// One authoritative resolver for every native consumer. User-configured
/// starts intentionally override subscribed calendar boundaries. When no
/// usable boundary exists, keep the user's selected term instead of guessing
/// from hard-coded month ranges.
pub(crate) fn current_term_for(workspace: &Value, date: chrono::NaiveDate) -> Option<String> {
    let mut starts: Vec<(chrono::NaiveDate, String, u8)> = Vec::new();
    let mut configured = HashSet::new();
    if let Some(years) = workspace
        .pointer("/academicProfile/years")
        .and_then(Value::as_array)
    {
        for year in years {
            let Some(academic_year) = year.get("academicYear").and_then(Value::as_i64) else {
                continue;
            };
            for quarter in ["1Q", "2Q", "3Q", "4Q"] {
                if let Some(start) = year
                    .pointer(&format!("/quarterStarts/{quarter}"))
                    .and_then(Value::as_str)
                    .and_then(|value| chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())
                {
                    configured.insert((academic_year, quarter));
                    starts.push((start, format!("{academic_year}-{quarter}"), 2));
                }
            }
        }
    }
    if let Some(days) = workspace.get("academicCalendar").and_then(Value::as_array) {
        for day in days {
            if day.get("deletedAt").is_some() || day.get("missingSince").is_some() {
                continue;
            }
            if day.get("type").and_then(Value::as_str) != Some("quarter-start") {
                continue;
            }
            if let (Some(start), Some(year), Some(quarter)) = (
                day.get("date")
                    .and_then(Value::as_str)
                    .and_then(|value| chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()),
                day.get("academicYear").and_then(Value::as_i64),
                day.get("quarter").and_then(Value::as_str),
            ) {
                if configured.contains(&(year, quarter)) {
                    continue;
                }
                starts.push((start, format!("{year}-{quarter}"), 1));
            }
        }
    }
    starts
        .into_iter()
        .filter(|(start, _, _)| start <= &date)
        .max_by_key(|(start, _, priority)| (*start, *priority))
        .map(|(_, term, _)| term)
        .or_else(|| {
            workspace
                .get("selectedTerm")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
}

#[cfg(test)]
#[path = "../tests/schedule__calendar.rs"]
mod tests;
