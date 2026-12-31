//! The browsable Today agenda, including row labels and their refresh time.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::error::RuleError;
use crate::schedule::calendar::CalendarState;
use crate::schedule::exams::{today_exams, ExamView};
use crate::schedule::occurrence::Occurrence;
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::{next_assignment_boundary, task_view, TaskView};
use crate::views::today::{
    class_moment, recent_items, timed_classes, today_agenda_between, RecentItem, LOOKAHEAD_DAYS,
};
use crate::workspace::contracts::{ImportantDate, Workspace};
use crate::workspace::dates::{add_days, at, jst, parse_civil_date, start_of_next_day, tokyo_date};
use crate::workspace::periods::teaching_periods;
use crate::workspace::rows::Shown;
use chrono::{DateTime, Datelike, Duration, FixedOffset};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TodayAgenda {
    pub date: String,
    pub today: String,
    pub week: Vec<AgendaDate>,
    pub rows: Vec<AgendaRow>,
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub important_dates: Vec<Shown<ImportantDate>>,
    pub calendar_notice: Option<String>,
    pub day_kind: AgendaDayKind,
    pub next_class: Option<Occurrence>,
    pub exams: Vec<ExamView>,
    pub tasks: TaskView,
    /// Today's new grades and materials, still unopened, whatever date is
    /// browsed: the first few, as the phones' Today has them.
    pub recent: Vec<RecentItem>,
    /// The rest of them, in the same order, for the fold.
    pub more_recent: Vec<RecentItem>,
    pub next_boundary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AgendaDate {
    pub date: String,
    pub has_items: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AgendaRow {
    pub occurrence: Occurrence,
    pub status: Option<AgendaStatus>,
    pub highlighted: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum AgendaStatus {
    Earlier,
    Now,
    Next,
    Later,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum AgendaDayKind {
    TeachingDay,
    Weekend,
    ExamPeriod,
    NoClasses,
}

pub fn read(
    workspace: &Workspace,
    school: &SchoolReads,
    date: Option<&str>,
    now: DateTime<FixedOffset>,
) -> Result<TodayAgenda, RuleError> {
    let now = now.with_timezone(&jst()?);
    let today = tokyo_date(now);
    let date = date.unwrap_or(&today);
    let is_today = date == today;
    let civil = parse_civil_date(date)?;
    let weekday = civil.weekday().num_days_from_monday();
    let monday = (civil - Duration::days(i64::from(weekday))).to_string();
    let last = add_days(date, LOOKAHEAD_DAYS)?;
    let days = today_agenda_between(workspace, school, &monday, &last)?;
    let week = days[..7]
        .iter()
        .map(|day| AgendaDate {
            date: day.date.clone(),
            has_items: !day.occurrences.is_empty(),
        })
        .collect();
    let (day, next_days) = days
        .split_at(weekday as usize)
        .1
        .split_first()
        .ok_or_else(|| RuleError::Compatibility("missing selected date in agenda".into()))?;
    let periods = teaching_periods(workspace)?;
    let classes = timed_classes(day, &periods)?;
    let later = next_days
        .iter()
        .map(|day| timed_classes(day, &periods))
        .collect::<Result<Vec<_>, _>>()?;
    let selected_time = if is_today { now } else { at(date, "00:00")? };
    let moment = class_moment(selected_time, &classes, &later);
    let next = moment.upcoming.first().map(|item| &item.occurrence);
    let current = moment.current.as_ref().map(|item| &item.occurrence);
    let highlighted = current.or(next).map(|row| &row.key);
    // Only on today are rows over, under way or still to come.
    let blocks = day.occurrences.iter();
    let spans = if is_today {
        blocks.clone().map(span).collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    let status = |index: usize, block: &Occurrence| {
        let (start, end) = *spans.get(index)?;
        Some(if end <= now {
            AgendaStatus::Earlier
        } else if start <= now {
            AgendaStatus::Now
        } else if next.is_some_and(|next| next.key == block.key) {
            AgendaStatus::Next
        } else {
            AgendaStatus::Later
        })
    };
    let rows = blocks.enumerate().map(|(index, block)| AgendaRow {
        occurrence: block.clone(),
        status: status(index, block),
        highlighted: is_today && highlighted == Some(&block.key),
    });
    // Every exam of the next two weeks: how many to show at first is the
    // shells' call (Today shows three and folds the rest, on every platform).
    let exams = today_exams(workspace, school, now, date.max(&today))?;

    let row_changes = spans.iter().flat_map(|(start, end)| [*start, *end]);
    let boundary = row_changes
        .filter(|at| *at > now)
        .chain(exams.iter().map(|(_, end)| *end))
        .chain(next_assignment_boundary(workspace, now))
        .fold(start_of_next_day(&today)?, DateTime::min);
    let next_class = next.filter(|row| row.date.as_str() > date).cloned();
    let (recent, more_recent) = recent_items(workspace, now, &today);
    let notice = day.calendar_state.as_ref().map(CalendarState::label);
    Ok(TodayAgenda {
        date: date.into(),
        today,
        week,
        rows: rows.collect(),
        important_dates: day.important_dates.clone(),
        calendar_notice: notice.filter(|label| !label.is_empty()).map(str::to_owned),
        day_kind: if weekday >= 5 {
            AgendaDayKind::Weekend
        } else if day.exam_period {
            AgendaDayKind::ExamPeriod
        } else if day.no_classes {
            AgendaDayKind::NoClasses
        } else {
            AgendaDayKind::TeachingDay
        },
        next_class,
        exams: exams.into_iter().map(|(exam, _)| exam).collect(),
        tasks: task_view(workspace, now)?,
        recent,
        more_recent,
        next_boundary: boundary.to_rfc3339(),
    })
}

/// When a block starts and ends.
fn span(block: &Occurrence) -> Result<(DateTime<FixedOffset>, DateTime<FixedOffset>), RuleError> {
    let end_date = block.end_date.as_deref().unwrap_or(&block.date);
    Ok((at(&block.date, &block.start_time)?, at(end_date, &block.end_time)?))
}
