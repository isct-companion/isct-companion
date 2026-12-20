//! Date-first calendar content, shared by the interactive view and ICS export.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::error::RuleError;
use crate::schedule::agenda_layout::finalize_agenda;
use crate::schedule::axis::{axis_for_occurrences, TimetableAxis};
use crate::schedule::calendar::{
    self, calendar_state, current_term_for, shown_label, TimetableYear,
};
use crate::schedule::exams::{exam_terms, published_sessions_by_date, years_reaching};
use crate::schedule::occurrence::{personal_occurrences, week_length, CourseSessions, Occurrence};
use crate::schedule::school_reads::SchoolReads;
use crate::text::locale::ContentLanguage;
use crate::workspace::dates::{add_days, parse_civil_date, Term};
use crate::workspace::periods::teaching_periods;
use crate::workspace::records::{array, text, visible};
use chrono::Datelike;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TimetablePage {
    pub monday: String,
    pub agendas: Vec<DatedAgenda>,
    pub axis: TimetableAxis,
}

pub(crate) fn timetable_weeks(
    workspace: &Value,
    school: &SchoolReads,
    monday: &str,
    reach: u8,
) -> Result<Vec<TimetablePage>, RuleError> {
    if reach > 4 || parse_civil_date(monday)?.weekday() != chrono::Weekday::Mon {
        return Err(RuleError::InvalidInput(
            "timetable requires a Monday and up to four surrounding weeks".into(),
        ));
    }
    let reach = 7 * i64::from(reach);
    let first = add_days(monday, -reach)?;
    let last = add_days(monday, reach + 6)?;
    let periods = teaching_periods(workspace)?;
    let agendas = calendar_between(workspace, school, &first, &last)?;
    agendas
        .chunks(7)
        .map(|week| {
            // Classes, exams and personal events, Monday to Friday and the
            // weekend days the week reaches.
            let days = &week[..class_week_length(workspace, &week[0].date, &week[5..])?];
            let axis =
                axis_for_occurrences(&periods, days.iter().flat_map(|day| &day.occurrences))?;
            Ok(TimetablePage {
                monday: days[0].date.clone(),
                agendas: days.to_vec(),
                axis,
            })
        })
        .collect()
}

/// The days from Monday the class timetable shows for the week of `monday`:
/// Monday to Friday, on to Saturday or Sunday when a quarter the week falls
/// in meets then every week (`week_length`), or when something takes place
/// that day this week. `weekend` holds the week's Saturday and Sunday.
pub(crate) fn class_week_length(
    workspace: &Value,
    monday: &str,
    weekend: &[DatedAgenda],
) -> Result<usize, RuleError> {
    let mut length = weekend
        .iter()
        .rposition(|day| !day.occurrences.is_empty())
        .map_or(5, |last| 6 + last);
    let mut terms = Vec::new();
    for offset in 0..7 {
        let date = parse_civil_date(&add_days(monday, offset)?)?;
        if let Some(term) = current_term_for(workspace, date) {
            if !terms.contains(&term) {
                length = length.max(usize::from(week_length(workspace, &term)));
                terms.push(term);
            }
        }
    }
    Ok(length)
}

/// The academic year's weeks for the week picker, each with the days the
/// class timetable shows for it, so a week's range reads as the timetable's.
pub(crate) fn timetable_year(
    workspace: &Value,
    school: &SchoolReads,
    year: i32,
) -> Result<TimetableYear, RuleError> {
    let mut year = calendar::timetable_year(workspace, year)?;
    // One calendar read covers at most 52 weeks (`calendar_between`'s limit).
    for weeks in year.weeks.chunks_mut(52) {
        let first = weeks[0].monday.clone();
        let last = add_days(&weeks[weeks.len() - 1].monday, 6)?;
        let agendas = calendar_between(workspace, school, &first, &last)?;
        for (week, days) in weeks.iter_mut().zip(agendas.chunks(7)) {
            week.days = class_week_length(workspace, &week.monday, &days[5..])? as u8;
        }
    }
    Ok(year)
}

/// The Monday the class timetable opens on for `date`: the week of `date`,
/// or the coming one on a weekend day that week does not show.
pub(crate) fn class_week_monday(
    workspace: &Value,
    school: &SchoolReads,
    date: &str,
) -> Result<String, RuleError> {
    let weekday = parse_civil_date(date)?.weekday().num_days_from_monday() as usize;
    let monday = add_days(date, -(weekday as i64))?;
    if weekday < 5 {
        return Ok(monday);
    }
    let weekend = calendar_between(
        workspace,
        school,
        &add_days(&monday, 5)?,
        &add_days(&monday, 6)?,
    )?;
    if weekday < class_week_length(workspace, &monday, &weekend)? {
        Ok(monday)
    } else {
        add_days(&monday, 7)
    }
}

/// Inclusive civil-date range with the timetable's cancellation context.
pub fn calendar_between(
    workspace: &Value,
    school: &SchoolReads,
    from: &str,
    to: &str,
) -> Result<Vec<DatedAgenda>, RuleError> {
    calendar_between_with_personal(workspace, school, from, to, true)
}

pub(crate) fn calendar_between_with_personal(
    workspace: &Value,
    school: &SchoolReads,
    from: &str,
    to: &str,
    include_personal: bool,
) -> Result<Vec<DatedAgenda>, RuleError> {
    calendar_between_with_options(workspace, school, from, to, include_personal, true)
}

pub(crate) fn calendar_between_with_options(
    workspace: &Value,
    school: &SchoolReads,
    from: &str,
    to: &str,
    include_personal: bool,
    include_cancelled: bool,
) -> Result<Vec<DatedAgenda>, RuleError> {
    let start = parse_civil_date(from)?;
    let end = parse_civil_date(to)?;
    let days = (end - start).num_days();
    if !(0..=366).contains(&days) {
        return Err(RuleError::InvalidInput(
            "date range must be ordered and no longer than 367 days".into(),
        ));
    }
    let periods = teaching_periods(workspace)?;
    // Only the years the range reaches, those of the classes and exams moved
    // into it included: a quarter's class can be moved across a quarter or
    // year boundary, but older years are never walked.
    let years = years_reaching(workspace, from, to)?;
    let mut terms = exam_terms(workspace, school);
    for event in array(workspace, "events").iter().filter(|row| visible(row)) {
        if let Some(term) = text(event, "termId") {
            terms.insert(term.into());
        }
    }
    for year in &years {
        for quarter in 1..=4 {
            terms.insert(format!("{year}-{quarter}Q"));
        }
    }
    let sources = terms
        .iter()
        .filter(|term| Term::parse(term).is_ok_and(|term| years.contains(&term.year)))
        .map(|term| {
            Ok((
                CourseSessions::new(workspace, &school.rooms, term)?,
                published_sessions_by_date(workspace, school, term),
            ))
        })
        .collect::<Result<Vec<_>, RuleError>>()?;
    let language = ContentLanguage::of(workspace);
    let mut agendas = Vec::with_capacity((days + 1) as usize);
    for offset in 0..=days {
        let date = (start + chrono::Duration::days(offset)).to_string();
        let state = calendar_state(workspace, &date);
        let state_kind = state.as_ref().and_then(|row| text(row, "type"));
        let active_ranges: Vec<_> = sources
            .iter()
            .filter_map(|(sessions, _)| sessions.range.as_ref())
            .filter(|range| range.contains(&date))
            .collect();
        let outside_teaching = !active_ranges.is_empty()
            && state_kind != Some("replacement")
            && active_ranges
                .iter()
                .all(|range| range.outside_teaching(&date));
        let exam_period = active_ranges.iter().any(|range| {
            range.exam_ranges.as_ref().is_some_and(|ranges| {
                ranges
                    .iter()
                    .any(|range| date >= range.start && date <= range.end)
            })
        });
        let weekly_classes_stop =
            outside_teaching || matches!(state_kind, Some("holiday" | "no-class" | "break"));
        let mut blocks = Vec::new();
        for (sessions, exams) in &sources {
            blocks.extend(sessions.blocks_on(
                &date,
                exams.get(&date).map(Vec::as_slice).unwrap_or_default(),
                include_cancelled,
            )?);
        }
        if include_personal {
            let events: Vec<_> = array(workspace, "events")
                .iter()
                .filter(|event| {
                    visible(event)
                        && sources.iter().any(|(sessions, _)| {
                            text(event, "termId") == Some(sessions.term)
                                && sessions
                                    .range
                                    .as_ref()
                                    .is_some_and(|range| range.contains(&date))
                        })
                })
                .cloned()
                .collect();
            blocks.extend(personal_occurrences(&date, &events)?);
        }
        let important_dates: Vec<_> = array(workspace, "importantDates")
            .iter()
            .filter(|row| {
                visible(row)
                    && text(row, "startDate").is_some_and(|from| date.as_str() >= from)
                    && text(row, "endDate").is_some_and(|to| date.as_str() <= to)
            })
            .map(|row| shown_label(row, language))
            .collect();
        let state_label = state
            .as_ref()
            .and_then(|row| text(row, "label"))
            .filter(|label| !label.is_empty());
        let mut notices: Vec<_> = state_label
            .into_iter()
            .chain(important_dates.iter().filter_map(|row| text(row, "label")))
            .filter(|label| !label.is_empty())
            .collect();
        let occurrences = finalize_agenda(blocks, &periods)?;
        // Exams and timetable classes still happen when the weekly pattern
        // stops; such a day must not read as a day without classes.
        let no_classes =
            weekly_classes_stop && !occurrences.iter().any(Occurrence::is_active_class);
        if notices.is_empty() && weekly_classes_stop {
            notices.push(match (exam_period, language == ContentLanguage::Ja) {
                (true, true) => "試験期間",
                (true, false) => "Exam period",
                (false, true) => "授業なし",
                (false, false) => "No classes",
            });
        }
        let calendar_notice = (!notices.is_empty()).then(|| notices.join(" · "));
        agendas.push(DatedAgenda {
            occurrences,
            date,
            calendar_state: state,
            important_dates,
            no_classes,
            calendar_notice,
            exam_period,
        });
    }
    Ok(agendas)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct DatedAgenda {
    pub date: String,
    pub occurrences: Vec<Occurrence>,
    #[cfg_attr(feature = "ts", ts(type = "unknown | null"))]
    pub calendar_state: Option<Value>,
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub important_dates: Vec<Value>,
    pub no_classes: bool,
    pub calendar_notice: Option<String>,
    #[serde(skip)]
    pub exam_period: bool,
}
