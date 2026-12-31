//! Date-first calendar content, shared by the interactive view and ICS export.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::error::RuleError;
use crate::schedule::agenda_layout::finalize_agenda;
use crate::schedule::axis::{axis_for_occurrences, TimetableAxis};
use crate::schedule::calendar::{calendar_state, current_term_for, shown_date, CalendarState};
use crate::schedule::exams::{exam_terms, years_reaching};
use crate::schedule::occurrence::{
    personal_occurrences, week_length, AgendaOptions, CourseSessions, Occurrence,
};
use crate::schedule::school_reads::SchoolReads;
use crate::text::locale::ContentLanguage;
use crate::workspace::contracts::{ImportantDate, PersonalEvent, Workspace};
use crate::workspace::dates::{add_days, parse_civil_date, Term};
use crate::workspace::periods::{teaching_periods, TeachingPeriod};
use crate::workspace::rows::{self, Shown};
use chrono::{Datelike, Duration};
use serde::Serialize;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TimetablePage {
    pub monday: String,
    pub agendas: Vec<DatedAgenda>,
    pub axis: TimetableAxis,
}

pub(crate) fn timetable_weeks(
    workspace: &Workspace,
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
    workspace: &Workspace,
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
        let term = current_term_for(workspace, date);
        if !terms.contains(&term) {
            length = length.max(usize::from(week_length(workspace, &term)));
            terms.push(term);
        }
    }
    Ok(length)
}

/// The Monday the class timetable opens on for `date`: the week of `date`,
/// or the coming one on a weekend day that week does not show.
pub(crate) fn class_week_monday(
    workspace: &Workspace,
    school: &SchoolReads,
    date: &str,
) -> Result<String, RuleError> {
    let weekday = parse_civil_date(date)?.weekday().num_days_from_monday() as usize;
    let monday = add_days(date, -(weekday as i64))?;
    if weekday < 5 {
        return Ok(monday);
    }
    let weekend =
        calendar_between(workspace, school, &add_days(&monday, 5)?, &add_days(&monday, 6)?)?;
    if weekday < class_week_length(workspace, &monday, &weekend)? {
        Ok(monday)
    } else {
        add_days(&monday, 7)
    }
}

/// Inclusive civil-date range with the timetable's cancellation context.
pub fn calendar_between(
    workspace: &Workspace,
    school: &SchoolReads,
    from: &str,
    to: &str,
) -> Result<Vec<DatedAgenda>, RuleError> {
    let options = AgendaOptions {
        include_personal: true,
        include_cancelled_courses: true,
    };
    calendar_with(workspace, school, from, to, options)
}

pub(crate) fn calendar_with(
    workspace: &Workspace,
    school: &SchoolReads,
    from: &str,
    to: &str,
    options: AgendaOptions,
) -> Result<Vec<DatedAgenda>, RuleError> {
    let start = parse_civil_date(from)?;
    let days = (parse_civil_date(to)? - start).num_days();
    if !(0..=366).contains(&days) {
        return Err(RuleError::InvalidInput(
            "date range must be ordered and no longer than 367 days".into(),
        ));
    }
    let sources = AgendaSources {
        workspace,
        periods: teaching_periods(workspace)?,
        terms: reaching_terms(workspace, school, from, to)?,
        events: rows::visible(&workspace.events).collect(),
        options,
    };
    let dates = (0..=days).map(|offset| start + Duration::days(offset));
    dates.map(|date| sources.day(date.to_string())).collect()
}

/// Every quarter with something in `from..=to`: a quarter's class can be moved
/// across a quarter or year boundary.
fn reaching_terms<'a>(
    workspace: &'a Workspace,
    school: &'a SchoolReads,
    from: &str,
    to: &str,
) -> Result<Vec<CourseSessions<'a>>, RuleError> {
    let years = years_reaching(workspace, from, to)?;
    let mut terms = exam_terms(workspace, school);
    terms.extend(rows::visible(&workspace.events).map(|event| event.term_id.clone()));
    for year in &years {
        terms.extend((1..=4).map(|quarter| format!("{year}-{quarter}Q")));
    }
    terms.retain(|term| Term::parse(term).is_ok_and(|term| years.contains(&term.year)));
    let sessions = terms.iter();
    sessions
        .map(|term| CourseSessions::for_term(workspace, school, term))
        .collect()
}

/// What the days of a range are drawn from.
struct AgendaSources<'a> {
    workspace: &'a Workspace,
    periods: Vec<TeachingPeriod>,
    terms: Vec<CourseSessions<'a>>,
    events: Vec<&'a PersonalEvent>,
    options: AgendaOptions,
}

impl AgendaSources<'_> {
    fn day(&self, date: String) -> Result<DatedAgenda, RuleError> {
        let state = calendar_state(self.workspace, &date);
        let replaced = state
            .as_ref()
            .is_some_and(|state| state.day_type() == "replacement");
        let ranges = self.terms.iter().filter_map(|term| term.range.as_ref());
        let quarters: Vec<_> = ranges.filter(|range| range.contains(&date)).collect();
        let outside_teaching = !quarters.is_empty()
            && !replaced
            && quarters.iter().all(|range| range.outside_teaching(&date));
        let weekly_classes_stop =
            outside_teaching || state.as_ref().is_some_and(CalendarState::is_closed);
        let exam_period = quarters.iter().any(|range| range.is_exam_day(&date));
        let occurrences = finalize_agenda(self.blocks_on(&date)?, &self.periods)?;
        let language = self.workspace.settings.language();
        let important_dates: Vec<_> = rows::visible(&self.workspace.important_dates)
            .filter(|row| date >= row.start_date && date <= row.end_date)
            .map(|row| shown_date(row, language))
            .collect();

        let label = state.as_ref().map(CalendarState::label).into_iter();
        let mut notices: Vec<_> = label
            .chain(important_dates.iter().map(|row| row.label.as_str()))
            .filter(|label| !label.is_empty())
            .collect();
        if notices.is_empty() && weekly_classes_stop {
            notices.push(match (exam_period, language) {
                (true, ContentLanguage::Ja) => "試験期間",
                (true, ContentLanguage::En) => "Exam period",
                (false, ContentLanguage::Ja) => "授業なし",
                (false, ContentLanguage::En) => "No classes",
            });
        }
        Ok(DatedAgenda {
            calendar_notice: (!notices.is_empty()).then(|| notices.join(" · ")),
            // Exams and timetable classes still happen when the weekly pattern
            // stops; such a day must not read as a day without classes.
            no_classes: weekly_classes_stop && !occurrences.iter().any(Occurrence::is_active_class),
            occurrences,
            date,
            calendar_state: state,
            important_dates,
            exam_period,
        })
    }

    fn blocks_on(&self, date: &str) -> Result<Vec<Occurrence>, RuleError> {
        let mut blocks = Vec::new();
        for term in &self.terms {
            blocks.extend(term.blocks_on(date, self.options.include_cancelled_courses)?);
        }
        if self.options.include_personal {
            let events = self.events.iter().copied().filter(|event| {
                self.terms.iter().any(|term| {
                    let range = term.range.as_ref();
                    event.term_id == term.term && range.is_some_and(|range| range.contains(date))
                })
            });
            blocks.extend(personal_occurrences(date, events)?);
        }
        Ok(blocks)
    }
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct DatedAgenda {
    pub date: String,
    pub occurrences: Vec<Occurrence>,
    #[cfg_attr(feature = "ts", ts(type = "unknown | null"))]
    pub calendar_state: Option<CalendarState>,
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub important_dates: Vec<Shown<ImportantDate>>,
    pub no_classes: bool,
    pub calendar_notice: Option<String>,
    #[serde(skip)]
    pub exam_period: bool,
}
