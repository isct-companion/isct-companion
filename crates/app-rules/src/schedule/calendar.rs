//! The academic calendar: what a day, a quarter and an academic year are, by
//! the school's published days and the person's own.
use crate::error::RuleError;
use crate::text::locale::ContentLanguage;
use crate::workspace::contracts::{
    AcademicCalendarDay, AcademicYearConfig, CalendarException, DateRange, ImportantDate, Quarter,
    QuarterStarts, Workspace,
};
use crate::workspace::dates::{add_days, parse_civil_date, Term};
use crate::workspace::rows::{self, shell_json, Shown};
use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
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

    /// Whether `date` is in the final-exam and make-up period.
    pub(crate) fn is_exam_day(&self, date: &str) -> bool {
        let mut ranges = self.exam_ranges.iter().flatten();
        ranges.any(|range| (range.start.as_str()..=range.end.as_str()).contains(&date))
    }
}

/// The school's day as published, beside the person's own.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialDay {
    #[serde(rename = "type")]
    pub day_type: String,
    pub replacement_day: Option<u8>,
    pub label: String,
}

/// The person's own day as stored, for the form that edits it.
#[derive(Clone, Debug)]
pub struct OwnDay(pub CalendarException);

impl Serialize for OwnDay {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let row = shell_json(&self.0).map_err(serde::ser::Error::custom)?;
        row.serialize(serializer)
    }
}

/// What the calendar says of a date: the person's own day, or the school's.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum CalendarState {
    Own(Box<Shown<CalendarException>>),
    Official(Box<Shown<AcademicCalendarDay>>),
}

impl CalendarState {
    pub fn date(&self) -> &str {
        match self {
            Self::Own(day) => &day.row.date,
            Self::Official(day) => &day.row.date,
        }
    }

    pub fn day_type(&self) -> &str {
        match self {
            Self::Own(day) => day.row.exception_type.as_str(),
            Self::Official(day) => &day.row.day_type,
        }
    }

    /// Whether no classes meet on it.
    pub(crate) fn is_closed(&self) -> bool {
        matches!(self.day_type(), "holiday" | "no-class" | "break")
    }

    pub fn replacement_day(&self) -> Option<u8> {
        match self {
            Self::Own(day) => day.row.replacement_day,
            Self::Official(day) => day.row.replacement_day,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Own(day) => &day.label,
            Self::Official(day) => &day.label,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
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
    pub official: Option<OfficialDay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "unknown | null"))]
    pub exception: Option<OwnDay>,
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

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AcademicYearCalendar {
    pub year: i32,
    pub quarters: Vec<QuarterView>,
    pub days: Vec<CalendarDayView>,
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub important_dates: Vec<Shown<ImportantDate>>,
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

pub(crate) fn timetable_year(workspace: &Workspace, year: i32) -> Result<TimetableYear, RuleError> {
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
        weeks.push(timetable_week(&ranges, monday));
        monday += Duration::days(7);
    }
    Ok(TimetableYear { year, quarters, weeks })
}

/// The week `monday` names, among the quarters of its year.
fn timetable_week(ranges: &[(String, QuarterRange)], monday: NaiveDate) -> TimetableWeek {
    let days: Vec<_> = monday.iter_days().take(7).collect();
    // A week the next quarter starts in (often a Thursday or a
    // Saturday) is that quarter's week 1, even when the previous
    // quarter's last days fall in it: the latest day decides, the same
    // count Today shows from the start day on.
    let found = days.iter().rev().find_map(|day| {
        let mut ranges = ranges.iter();
        ranges.find_map(|(term, range)| Some((term, teaching_week(range, *day)?)))
    });
    // The previous quarter's exams can fall in the week the next one
    // starts in, so every quarter's exam days count.
    let mut exam_ranges = ranges
        .iter()
        .flat_map(|(_, range)| range.exam_ranges.iter().flatten());
    let exams = exam_ranges.any(|exam| {
        let (start, end) = (parse_civil_date(&exam.start), parse_civil_date(&exam.end));
        let (Ok(start), Ok(end)) = (start, end) else {
            return false;
        };
        days[..5].iter().any(|day| (start..=end).contains(day))
    });
    TimetableWeek {
        monday: monday.to_string(),
        term: found.map(|(term, _)| term.clone()),
        week: found.map(|(_, week)| week),
        exams,
    }
}

/// The exception or official calendar row for `date`, its label in the
/// content language.
pub(crate) fn calendar_state(workspace: &Workspace, date: &str) -> Option<CalendarState> {
    let own = rows::visible(&workspace.exceptions).find(|day| day.date == date);
    if let Some(own) = own {
        // A label of blanks shows as none.
        let label = Some(&own.label).filter(|label| !label.trim().is_empty());
        return Some(CalendarState::Own(Box::new(Shown {
            row: own.clone(),
            label: label.cloned().unwrap_or_default(),
        })));
    }
    let official = rows::visible(&workspace.academic_calendar);
    let day = official
        .filter(|day| day.marks_a_day())
        .find(|day| day.date == date)?;
    Some(CalendarState::Official(Box::new(Shown {
        row: day.clone(),
        label: day
            .shown_label(workspace.settings.language())
            .unwrap_or_default(),
    })))
}

impl AcademicCalendarDay {
    /// Whether it says something of the day itself, not of a quarter.
    fn marks_a_day(&self) -> bool {
        DAY_TYPES.contains(&self.day_type.as_str())
    }

    /// Its academic year: the one it names, else its date's.
    pub(crate) fn year(&self) -> Option<i32> {
        self.academic_year
            .or_else(|| academic_year_of(&self.date).ok())
    }

    /// The label an official calendar row shows. A replacement day's is made
    /// from its structured `replacementDay`, so it reads in the content language
    /// although Isct-Data words it in Japanese only; any other row keeps its
    /// published label, in the other language when this one is missing. A
    /// personal exception keeps the label the person typed.
    fn shown_label(&self, language: ContentLanguage) -> Option<String> {
        const JA: [&str; 7] = ["月", "火", "水", "木", "金", "土", "日"];
        const EN: [&str; 7] = [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ];
        let weekday = self
            .replacement_day
            .filter(|_| self.day_type == "replacement");
        if let Some(day) = weekday.filter(|day| (1..=7).contains(day)) {
            let day = usize::from(day) - 1;
            return Some(match language {
                ContentLanguage::Ja => format!("{}曜日の授業", JA[day]),
                ContentLanguage::En => format!("{} timetable", EN[day]),
            });
        }
        self.label.pick(language).map(str::to_owned)
    }
}

/// An important date with its label in `language`, empty when it has none.
pub(crate) fn shown_date(row: &ImportantDate, language: ContentLanguage) -> Shown<ImportantDate> {
    Shown {
        label: row.label.pick(language).unwrap_or_default().to_owned(),
        row: row.clone(),
    }
}

pub(crate) fn quarter_range(
    workspace: &Workspace,
    term: &str,
) -> Result<Option<QuarterRange>, RuleError> {
    let term = Term::parse(term)?;
    let quarter = format!("{}Q", term.quarter);
    let next = term.next();
    let configured_year = profile_year(workspace, term.year);
    let next_profile = profile_year(workspace, next.year);
    let configured_start = configured_year
        .and_then(|year| year.quarter_starts.of(&quarter))
        .filter(|raw| parse_civil_date(raw).is_ok());
    let next_quarter = format!("{}Q", next.quarter);
    let configured_next = next_profile
        .and_then(|year| year.quarter_starts.of(&next_quarter))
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
    let quarter_start = rows::by_id(&workspace.academic_calendar, &canonical_id);
    let ranges = |ranges: Option<&Vec<DateRange>>| {
        let ranges = ranges?.iter();
        let ranges = ranges.map(|range| TeachingRange {
            start: range.start.clone(),
            end: range.end.clone(),
        });
        Some(ranges.collect::<Vec<_>>())
    };
    Ok(Some(QuarterRange {
        teaching_ranges: ranges(quarter_start.and_then(|row| row.teaching_ranges.as_ref())),
        exam_ranges: ranges(quarter_start.and_then(|row| row.exam_ranges.as_ref())),
        from: from.into(),
        to,
    }))
}

fn profile_year(workspace: &Workspace, year: i32) -> Option<&AcademicYearConfig> {
    let years = &workspace.academic_profile.years;
    years.iter().find(|config| config.academic_year == year)
}

impl QuarterStarts {
    /// The start of `quarter` (`3Q`).
    pub(crate) fn of(&self, quarter: &str) -> Option<&str> {
        match quarter {
            "1Q" => Some(&self.q1),
            "2Q" => Some(&self.q2),
            "3Q" => Some(&self.q3),
            "4Q" => Some(&self.q4),
            _ => None,
        }
    }
}

fn boundary<'a>(workspace: &'a Workspace, year: i32, quarter: &str, kind: &str) -> Option<&'a str> {
    let exact = format!("calendar:{year}:{kind}:{quarter}");
    let prefix = format!("calendar:{year}:");
    let of_quarter = |row: &AcademicCalendarDay| {
        let named = row.quarter.as_ref().map(Quarter::as_str);
        named == Some(quarter) || row.meta.id == exact
    };
    rows::visible(&workspace.academic_calendar)
        .filter(|row| row.day_type == kind)
        .filter(|row| row.academic_year == Some(year) || row.meta.id.starts_with(&prefix))
        .find(|row| of_quarter(row))
        .map(|row| row.date.as_str())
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
    workspace: &Workspace,
    year: i32,
) -> Result<AcademicYearCalendar, RuleError> {
    if !(1900..=9999).contains(&year) {
        return Err(RuleError::InvalidInput("Invalid academic year.".into()));
    }
    let language = workspace.settings.language();
    let official = rows::visible(&workspace.academic_calendar);
    let official: Vec<_> = official.filter(|row| row.year() == Some(year)).collect();

    let configured = profile_year(workspace, year);
    let mut quarters = Vec::new();
    for quarter in QUARTERS {
        if let Some(range) = quarter_range(workspace, &format!("{year}-{quarter}"))? {
            quarters.push(QuarterView {
                quarter: quarter.into(),
                origin: match configured.and_then(|year| year.quarter_starts.of(quarter)) {
                    Some(own) if own == range.from => "own".into(),
                    _ => "official".into(),
                },
                from: range.from,
                to: range.to,
            });
        }
    }

    let important = rows::visible(&workspace.important_dates);
    let mut important_dates: Vec<_> = important
        .filter(|row| row.academic_year == year)
        .map(|row| shown_date(row, language))
        .collect();
    important_dates.sort_by(|a, b| a.row.start_date.cmp(&b.row.start_date));

    Ok(AcademicYearCalendar {
        year,
        quarters,
        days: calendar_days(workspace, &official, year),
        important_dates,
        published: !official.is_empty(),
    })
}

/// The year's days that differ from a usual one: the person's own, then the
/// school's they did not change, by date.
fn calendar_days(
    workspace: &Workspace,
    official: &[&AcademicCalendarDay],
    year: i32,
) -> Vec<CalendarDayView> {
    let language = workspace.settings.language();
    let marked = official.iter().filter(|row| row.marks_a_day());
    let published = marked.map(|row| {
        let label = row.shown_label(language);
        let day = OfficialDay {
            day_type: row.day_type.clone(),
            replacement_day: row.replacement_day,
            label: label.unwrap_or_else(|| row.date.clone()),
        };
        (row.date.as_str(), day)
    });
    let published: BTreeMap<_, _> = published.collect();

    let mut days = Vec::new();
    let mut changed = HashSet::new();
    for exception in rows::visible(&workspace.exceptions).filter(|row| in_year(&row.date, year)) {
        let official = published.get(exception.date.as_str()).cloned();
        changed.insert(exception.date.as_str());
        let origin = if official.is_some() { "changed" } else { "own" };
        days.push(CalendarDayView {
            date: exception.date.clone(),
            day_type: exception.exception_type.as_str().to_owned(),
            replacement_day: exception.replacement_day,
            label: exception.label.clone(),
            origin: origin.into(),
            official,
            exception: Some(OwnDay(exception.clone())),
        });
    }
    for (date, day) in published {
        if !changed.contains(date) {
            days.push(CalendarDayView {
                date: date.to_owned(),
                day_type: day.day_type,
                replacement_day: day.replacement_day,
                label: day.label,
                origin: "official".into(),
                official: None,
                exception: None,
            });
        }
    }
    days.sort_by(|left, right| left.date.cmp(&right.date));
    days
}

fn in_year(date: &str, year: i32) -> bool {
    date >= format!("{year}-04-01").as_str() && date <= format!("{}-03-31", year + 1).as_str()
}

/// One authoritative resolver for every native consumer. User-configured
/// starts intentionally override subscribed calendar boundaries. When no
/// usable boundary exists, keep the user's selected term instead of guessing
/// from hard-coded month ranges.
pub(crate) fn current_term_for(workspace: &Workspace, date: NaiveDate) -> String {
    let day = |date: &str| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok();
    let mut starts: Vec<(NaiveDate, String, u8)> = Vec::new();
    let mut configured = HashSet::new();
    for config in &workspace.academic_profile.years {
        let year = config.academic_year;
        for quarter in QUARTERS {
            let start = config.quarter_starts.of(quarter);
            if let Some(start) = start.and_then(day) {
                configured.insert((year, quarter));
                starts.push((start, format!("{year}-{quarter}"), 2));
            }
        }
    }
    let published = rows::visible(&workspace.academic_calendar);
    for row in published.filter(|row| row.day_type == "quarter-start") {
        let start = day(&row.date);
        let quarter = row.quarter.as_ref().map(Quarter::as_str);
        if let (Some(start), Some(year), Some(quarter)) = (start, row.academic_year, quarter) {
            if !configured.contains(&(year, quarter)) {
                starts.push((start, format!("{year}-{quarter}"), 1));
            }
        }
    }
    let started = starts.into_iter().filter(|(start, _, _)| start <= &date);
    let latest = started.max_by_key(|(start, _, priority)| (*start, *priority));
    latest.map_or_else(|| workspace.selected_term.clone(), |(_, term, _)| term)
}

#[cfg(test)]
#[path = "../tests/schedule__calendar.rs"]
mod tests;
