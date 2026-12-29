//! The one task timeline: what state an assignment is in, when it is due and
//! which group it belongs to.
use crate::error::RuleError;
use crate::schedule::course_scope::course_ids_by_term;
use crate::school::lms::is_assignment_page;
use crate::workspace::contracts::Assignment;
use crate::workspace::dates::{jst, parse_timestamp};
use crate::workspace::records::text;
use crate::workspace::rows;
use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;
use url::Url;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum DeadlineState {
    Remaining,
    Overdue,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum CountdownUnit {
    Days,
    Hours,
    Minutes,
    Seconds,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CountdownComponent {
    pub unit: CountdownUnit,
    pub count: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TaskDeadlineView {
    pub at: String,
    pub state: DeadlineState,
    pub units: Vec<CountdownComponent>,
    pub countdown_tone: String,
    pub next_change_at: Option<String>,
}

/// Assignments grouped for a list: what is pinned, upcoming work by
/// calendar day in Japan (today, tomorrow, the rest of this week through
/// Sunday, next week, later), work without a deadline, then past deadlines
/// newest first. Upcoming groups are ordered by deadline.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AssignmentGroups {
    pub pinned_ids: Vec<String>,
    pub due_today_ids: Vec<String>,
    pub due_tomorrow_ids: Vec<String>,
    /// After tomorrow, through Sunday.
    pub due_this_week_ids: Vec<String>,
    pub due_next_week_ids: Vec<String>,
    pub later_ids: Vec<String>,
    pub undated_ids: Vec<String>,
    /// Past deadlines shown immediately, newest first.
    pub past_recent_ids: Vec<String>,
    /// Older deadlines folded in the global and current-quarter archives.
    pub past_earlier_ids: Vec<String>,
    pub hidden_ids: Vec<String>,
}

impl AssignmentGroups {
    fn open_ids(&self) -> Vec<String> {
        [
            &self.pinned_ids,
            &self.past_recent_ids,
            &self.due_today_ids,
            &self.due_tomorrow_ids,
            &self.due_this_week_ids,
            &self.due_next_week_ids,
            &self.later_ids,
            &self.undated_ids,
        ]
        .into_iter()
        .flatten()
        .cloned()
        .collect()
    }

    pub(crate) fn filtered(&self, keep: impl Fn(&str) -> bool) -> Self {
        let select = |ids: &[String]| ids.iter().filter(|id| keep(id)).cloned().collect();
        Self {
            pinned_ids: select(&self.pinned_ids),
            due_today_ids: select(&self.due_today_ids),
            due_tomorrow_ids: select(&self.due_tomorrow_ids),
            due_this_week_ids: select(&self.due_this_week_ids),
            due_next_week_ids: select(&self.due_next_week_ids),
            later_ids: select(&self.later_ids),
            undated_ids: select(&self.undated_ids),
            past_recent_ids: select(&self.past_recent_ids),
            past_earlier_ids: select(&self.past_earlier_ids),
            hidden_ids: select(&self.hidden_ids),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TaskView {
    pub deadlines: BTreeMap<String, TaskDeadlineView>,
    pub states: BTreeMap<String, AssignmentState>,
    pub hand_in_availability: BTreeMap<String, HandInAvailability>,
    pub nearest_by_course: BTreeMap<String, String>,
    /// Upcoming unfinished assignments, in deadline order.
    pub pending_ids: Vec<String>,
    /// Work to attend to across all quarters.
    pub today: AssignmentGroups,
    /// Today's work in the order every list and widget shows it: pinned, then
    /// missed, then the nearest deadline first.
    pub today_ids: Vec<String>,
    /// All visible assignment records, including hidden and finished work.
    pub record: AssignmentGroups,
    /// Each quarter's record, scoped by the course's academic affiliation.
    pub by_term: BTreeMap<String, AssignmentGroups>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum AssignmentState {
    Open,
    Overdue,
    Closed,
    /// Marked done by the person, for work the LMS never hears of.
    Done,
    Submitted,
    Graded,
}

impl AssignmentState {
    /// Nothing is left to do.
    pub(crate) fn is_finished(self) -> bool {
        matches!(self, Self::Done | Self::Submitted | Self::Graded)
    }

    /// Whether the person may mark the work done, or take that back. What the
    /// LMS says is finished stays as it is.
    pub(crate) fn done_offered(self) -> bool {
        !matches!(self, Self::Submitted | Self::Graded)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum HandInAvailability {
    Unavailable,
    OpenLms,
    PrepareDraft,
}

/// An assignment's deadline; none without one, or with one that is no
/// timestamp.
pub fn due_at(row: &Assignment) -> Option<DateTime<FixedOffset>> {
    parse_timestamp(row.due_at.as_deref()?).ok()
}

/// Whether a deadline is over: from its own instant on, which is also when
/// Core wakes to move the work (`assignment_boundaries`).
pub fn deadline_passed(due: DateTime<FixedOffset>, now: DateTime<FixedOffset>) -> bool {
    due <= now
}

pub(crate) fn assignment_state(row: &Assignment, now: DateTime<FixedOffset>) -> AssignmentState {
    if let Some(state) = assignment_completion(row) {
        return state;
    }
    if due_at(row).is_some_and(|due| deadline_passed(due, now)) {
        if row.accepts_submission == Some(true) {
            AssignmentState::Overdue
        } else {
            AssignmentState::Closed
        }
    } else {
        AssignmentState::Open
    }
}

pub(crate) fn hand_in_availability(row: &Assignment, state: AssignmentState) -> HandInAvailability {
    let Some(url) = row.source_url.as_ref().filter(|url| !url.is_empty()) else {
        return HandInAvailability::Unavailable;
    };
    // Until its settings are read, an assignment counts as taking files, as
    // almost all do; the upload itself reads them again.
    let takes_files =
        row.takes_files != Some(false) && Url::parse(url).is_ok_and(|url| is_assignment_page(&url));
    match state {
        AssignmentState::Open | AssignmentState::Overdue if takes_files => {
            HandInAvailability::PrepareDraft
        }
        AssignmentState::Open
        | AssignmentState::Overdue
        | AssignmentState::Closed
        | AssignmentState::Done
        | AssignmentState::Submitted
        | AssignmentState::Graded => HandInAvailability::OpenLms,
    }
}

/// The LMS decides first; the person's own mark counts where it says nothing.
fn assignment_completion(row: &Assignment) -> Option<AssignmentState> {
    match row.submission.as_deref() {
        Some("graded") => Some(AssignmentState::Graded),
        Some("submitted") => Some(AssignmentState::Submitted),
        _ if row.submission_status.as_deref() == Some("submitted") => {
            Some(AssignmentState::Submitted)
        }
        _ if row.completed_at.is_some() => Some(AssignmentState::Done),
        _ => None,
    }
}

pub fn assignment_finished(row: &Assignment) -> bool {
    assignment_completion(row).is_some()
}

/// The calendar day a deadline belongs to in Japan. A deadline at exactly
/// midnight closes the day before, as the school's LMS shows it.
fn due_day(due: DateTime<FixedOffset>, zone: FixedOffset) -> NaiveDate {
    (due - Duration::milliseconds(1))
        .with_timezone(&zone)
        .date_naive()
}

fn monday_of(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_monday().into())
}

fn start_of(day: NaiveDate, zone: FixedOffset) -> Option<DateTime<FixedOffset>> {
    day.and_time(NaiveTime::MIN)
        .and_local_timezone(zone)
        .single()
}

#[derive(Clone, Copy)]
enum DueGroup {
    Today,
    Tomorrow,
    ThisWeek,
    NextWeek,
    Later,
}

/// Weeks start on Monday; tomorrow wins over "this week" and "next week".
fn due_group(day: NaiveDate, today: NaiveDate) -> DueGroup {
    let next_monday = monday_of(today) + Duration::days(7);
    if day <= today {
        DueGroup::Today
    } else if day == today + Duration::days(1) {
        DueGroup::Tomorrow
    } else if day < next_monday {
        DueGroup::ThisWeek
    } else if day < next_monday + Duration::days(7) {
        DueGroup::NextWeek
    } else {
        DueGroup::Later
    }
}

impl AssignmentGroups {
    fn upcoming(&mut self, group: DueGroup) -> &mut Vec<String> {
        match group {
            DueGroup::Today => &mut self.due_today_ids,
            DueGroup::Tomorrow => &mut self.due_tomorrow_ids,
            DueGroup::ThisWeek => &mut self.due_this_week_ids,
            DueGroup::NextWeek => &mut self.due_next_week_ids,
            DueGroup::Later => &mut self.later_ids,
        }
    }
}

/// Missed work stays on Today for a week.
const TODAY_MISSED_DAYS: i64 = 7;
/// The current quarter's record shows the last two weeks of past work.
const RECORD_RECENT_DAYS: i64 = 14;

/// Whether work missed at `due` is recent enough to show today.
pub fn missed_lately(due: DateTime<FixedOffset>, now: DateTime<FixedOffset>) -> bool {
    due >= now - Duration::days(TODAY_MISSED_DAYS)
}

/// Instants at which Today can move or remove an open assignment.
pub(crate) fn assignment_boundaries(
    workspace: &Value,
) -> impl Iterator<Item = DateTime<FixedOffset>> + '_ {
    rows::all::<Assignment>(workspace)
        .filter_map(|row| {
            let due = due_at(&row)?;
            let zone = jst().ok()?;
            let day = due_day(due, zone);
            let monday = monday_of(day);
            // The midnights at which the deadline enters next week, this
            // week, tomorrow and today; missed work leaves the recent list
            // just after the grace date.
            let groups = [
                monday - Duration::days(7),
                monday,
                day - Duration::days(1),
                day,
            ]
            .into_iter()
            .filter_map(move |day| start_of(day, zone));
            Some(groups.chain([
                due,
                due + Duration::days(TODAY_MISSED_DAYS) + Duration::milliseconds(1),
            ]))
        })
        .flatten()
}

pub(crate) fn next_assignment_boundary(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> Option<DateTime<FixedOffset>> {
    assignment_boundaries(workspace)
        .filter(|at| *at > now)
        .min()
}

/// Whether pinned work shows in a pinned group: Today's until it is
/// finished, the record's while its deadline is ahead or absent. The
/// grouping in [`task_view`] follows the same two rules, and a pin is offered
/// only where it shows.
pub(crate) fn shows_when_pinned(
    finished: bool,
    due: Option<DateTime<FixedOffset>>,
    now: DateTime<FixedOffset>,
) -> bool {
    !finished || due.is_none_or(|due| !deadline_passed(due, now))
}

pub(crate) fn task_view(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> Result<TaskView, RuleError> {
    let mut parsed = BTreeMap::new();
    let mut deadlines = BTreeMap::new();
    let mut states = BTreeMap::new();
    let mut availability = BTreeMap::new();
    let mut course_of = BTreeMap::new();
    let assignments: Vec<Assignment> = rows::all(workspace).collect();
    for row in &assignments {
        let id = row.meta.id.as_str();
        course_of.insert(id, row.course_id.as_str());
        let state = assignment_state(row, now);
        states.insert(id.to_owned(), state);
        availability.insert(id.to_owned(), hand_in_availability(row, state));
        if let Some(due) = due_at(row) {
            parsed.insert(id.to_owned(), due);
            deadlines.insert(id.to_owned(), deadline_view(due, now));
        }
    }
    let mut nearest_by_course = BTreeMap::<String, (DateTime<FixedOffset>, String)>::new();
    for row in assignments.iter().filter(|row| row.hidden != Some(true)) {
        let (id, course) = (row.meta.id.as_str(), row.course_id.as_str());
        let Some(due) = parsed.get(id) else {
            continue;
        };
        if deadline_passed(*due, now) || states.get(id).is_some_and(|state| state.is_finished()) {
            continue;
        }
        if nearest_by_course
            .get(course)
            .is_none_or(|(current, _)| due < current)
        {
            nearest_by_course.insert(course.into(), (*due, id.into()));
        }
    }
    let zone = jst()?;
    let today_date = now.with_timezone(&zone).date_naive();
    let recent_since = now - Duration::days(RECORD_RECENT_DAYS);
    let mut today = AssignmentGroups::default();
    let mut record = AssignmentGroups::default();
    let mut pending_ids = Vec::new();
    let mut upcoming = Vec::new();
    let mut undated = Vec::new();
    let mut past = Vec::new();
    let mut hidden = Vec::new();
    // Pinned work stays on Today until it is finished or unpinned.
    let mut today_pinned = Vec::new();
    for row in &assignments {
        let id = row.meta.id.as_str();
        let due = parsed.get(id).copied();
        let finished = states.get(id).is_some_and(|state| state.is_finished());
        let pinned = row.pinned == Some(true);
        if row.hidden == Some(true) {
            hidden.push((due, id));
            continue;
        }
        if pinned && !finished {
            today_pinned.push((due, id));
        }
        match due {
            Some(due) if deadline_passed(due, now) => past.push((due, id, finished, pinned)),
            Some(due) => upcoming.push((due, id, finished, pinned)),
            None => undated.push((id, pinned)),
        }
    }
    upcoming.sort_by_key(|(due, id, ..)| (*due, *id));
    for (due, id, finished, pinned) in upcoming {
        if !finished {
            pending_ids.push(id.into());
        }
        if pinned {
            record.pinned_ids.push(id.into());
            continue;
        }
        let groups: &mut [&mut AssignmentGroups] = if finished {
            &mut [&mut record]
        } else {
            &mut [&mut today, &mut record]
        };
        let group = due_group(due_day(due, zone), today_date);
        for groups in groups.iter_mut() {
            groups.upcoming(group).push(id.into());
        }
    }
    for (id, pinned) in undated {
        if pinned {
            record.pinned_ids.push(id.into());
        } else {
            record.undated_ids.push(id.into());
        }
    }
    today_pinned.sort_by_key(|(due, id)| (due.is_none(), *due, *id));
    today.pinned_ids = today_pinned.into_iter().map(|(_, id)| id.into()).collect();
    past.sort_by_key(|(due, id, ..)| std::cmp::Reverse((*due, *id)));
    for (due, id, finished, pinned) in past {
        if !finished && !pinned && missed_lately(due, now) {
            today.past_recent_ids.push(id.into());
        }
        if due >= recent_since {
            record.past_recent_ids.push(id.into());
        } else {
            record.past_earlier_ids.push(id.into());
        }
    }
    hidden.sort_by_key(|(due, id)| (due.is_none(), *due, *id));
    record.hidden_ids = hidden.into_iter().map(|(_, id)| id.into()).collect();
    let by_term = course_ids_by_term(workspace)
        .into_iter()
        .map(|(term, courses)| {
            let mut groups = record.filtered(|id| {
                course_of
                    .get(id)
                    .is_some_and(|course| courses.contains(*course))
            });
            if Some(term.as_str()) != text(workspace, "currentTerm") {
                groups.past_recent_ids.append(&mut groups.past_earlier_ids);
            }
            (term, groups)
        })
        .collect();
    Ok(TaskView {
        deadlines,
        states,
        hand_in_availability: availability,
        nearest_by_course: nearest_by_course
            .into_iter()
            .map(|(k, (_, v))| (k, v))
            .collect(),
        pending_ids,
        today_ids: today.open_ids(),
        today,
        record,
        by_term,
    })
}

pub(crate) fn deadline_view(
    due: DateTime<FixedOffset>,
    now: DateTime<FixedOffset>,
) -> TaskDeadlineView {
    const UNITS: [(CountdownUnit, i64); 4] = [
        (CountdownUnit::Days, 86_400),
        (CountdownUnit::Hours, 3_600),
        (CountdownUnit::Minutes, 60),
        (CountdownUnit::Seconds, 1),
    ];
    let elapsed = deadline_passed(due, now);
    let seconds = if elapsed { now - due } else { due - now }.num_seconds();
    let largest = UNITS
        .iter()
        .position(|(_, size)| seconds >= *size)
        .unwrap_or(UNITS.len() - 1);
    let (unit, size) = UNITS[largest];
    let count = seconds / size;
    let component = |unit, count| CountdownComponent {
        unit,
        count: u32::try_from(count).unwrap_or(u32::MAX),
    };
    let mut units = vec![component(unit, count)];
    let step = UNITS.get(largest + 1).map_or(1, |(unit, smaller)| {
        let next = (seconds % size) / smaller;
        if next > 0 {
            units.push(component(*unit, next));
        }
        *smaller
    });
    let bucket = seconds / step * step;
    let next = if elapsed {
        due.checked_add_signed(Duration::seconds(bucket + step))
    } else if seconds == 0 {
        Some(due)
    } else {
        // When counting down, the old value includes the exact boundary.
        // Refresh on the first representable UI millisecond after it.
        let boundary = due - Duration::seconds(bucket);
        DateTime::from_timestamp_millis(boundary.timestamp_millis() + 1)
            .map(|at| at.with_timezone(due.offset()))
    };
    let tone = if elapsed {
        "past"
    } else if seconds < 86_400 {
        "urgent"
    } else if seconds < 259_200 {
        "soon"
    } else {
        "normal"
    };
    TaskDeadlineView {
        at: due.to_rfc3339(),
        state: if elapsed {
            DeadlineState::Overdue
        } else {
            DeadlineState::Remaining
        },
        units,
        countdown_tone: tone.into(),
        next_change_at: next.map(|at| at.to_utc().to_rfc3339()),
    }
}
