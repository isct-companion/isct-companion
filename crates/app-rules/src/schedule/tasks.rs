//! The one task timeline: what state an assignment is in, when it is due and
//! which group it belongs to.
use crate::error::RuleError;
use crate::schedule::course_scope::course_ids_by_term;
use crate::school::lms::{is_assignment_page, Submission};
use crate::workspace::contracts::{Assignment, Workspace};
use crate::workspace::dates::{jst, parse_timestamp};
use crate::workspace::rows;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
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

/// How near a deadline is: past, within a day, within three days, or further.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum CountdownTone {
    Past,
    Urgent,
    Soon,
    Normal,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TaskDeadlineView {
    pub at: String,
    pub state: DeadlineState,
    pub units: Vec<CountdownComponent>,
    pub countdown_tone: CountdownTone,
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

    fn upcoming(&mut self, group: DueGroup) -> &mut Vec<String> {
        match group {
            DueGroup::Today => &mut self.due_today_ids,
            DueGroup::Tomorrow => &mut self.due_tomorrow_ids,
            DueGroup::ThisWeek => &mut self.due_this_week_ids,
            DueGroup::NextWeek => &mut self.due_next_week_ids,
            DueGroup::Later => &mut self.later_ids,
        }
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
    match row.submission {
        Some(Submission::Graded) => Some(AssignmentState::Graded),
        Some(Submission::Submitted) => Some(AssignmentState::Submitted),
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
    workspace: &Workspace,
) -> impl Iterator<Item = DateTime<FixedOffset>> + '_ {
    rows::visible(&workspace.assignments)
        .filter_map(|row| {
            let due = due_at(row)?;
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
    workspace: &Workspace,
    now: DateTime<FixedOffset>,
) -> Option<DateTime<FixedOffset>> {
    assignment_boundaries(workspace)
        .filter(|at| *at > now)
        .min()
}

/// Whether pinned work shows in a pinned group: Today's until it is
/// finished, the record's while its deadline is ahead or absent. The
/// grouping in [`Timeline`] follows the same two rules, and a pin is offered
/// only where it shows.
pub(crate) fn shows_when_pinned(
    finished: bool,
    due: Option<DateTime<FixedOffset>>,
    now: DateTime<FixedOffset>,
) -> bool {
    !finished || due.is_none_or(|due| !deadline_passed(due, now))
}

pub(crate) fn task_view(
    workspace: &Workspace,
    now: DateTime<FixedOffset>,
) -> Result<TaskView, RuleError> {
    let mut deadlines = BTreeMap::new();
    let mut states = BTreeMap::new();
    let mut hand_in = BTreeMap::new();
    let mut tasks = Vec::new();
    for row in rows::visible(&workspace.assignments) {
        let task = Task {
            row,
            due: due_at(row),
            state: assignment_state(row, now),
        };
        states.insert(task.id(), task.state);
        hand_in.insert(task.id(), hand_in_availability(row, task.state));
        if let Some(due) = task.due {
            deadlines.insert(task.id(), deadline_view(due, now));
        }
        tasks.push(task);
    }

    let timeline = Timeline::new(&tasks, now)?;
    let pending = timeline.upcoming.iter().map(|(_, task)| *task);
    let pending_ids = ids(pending.filter(|task| !task.state.is_finished()));
    let today = timeline.today();
    let mut record = timeline.record();
    record.hidden_ids = by_deadline(tasks.iter().filter(|task| task.is_hidden()));

    Ok(TaskView {
        deadlines,
        states,
        hand_in_availability: hand_in,
        nearest_by_course: nearest_by_course(&tasks, now),
        pending_ids,
        today_ids: today.open_ids(),
        today,
        by_term: record_by_term(workspace, &tasks, &record),
        record,
    })
}

/// A visible assignment and where it stands now.
struct Task<'a> {
    row: &'a Assignment,
    due: Option<DateTime<FixedOffset>>,
    state: AssignmentState,
}

impl Task<'_> {
    fn id(&self) -> String {
        self.row.meta.id.clone()
    }

    fn is_hidden(&self) -> bool {
        self.row.hidden == Some(true)
    }

    fn is_pinned(&self) -> bool {
        self.row.pinned == Some(true)
    }
}

fn ids<'a>(tasks: impl Iterator<Item = &'a Task<'a>>) -> Vec<String> {
    tasks.map(Task::id).collect()
}

/// The nearest deadline first, then what has none.
fn by_deadline<'a>(tasks: impl Iterator<Item = &'a Task<'a>>) -> Vec<String> {
    let mut tasks: Vec<_> = tasks.collect();
    tasks.sort_by_key(|task| (task.due.is_none(), task.due, &task.row.meta.id));
    ids(tasks.into_iter())
}

/// The assignments the person did not hide, by where their deadline stands.
struct Timeline<'a> {
    now: DateTime<FixedOffset>,
    /// Nearest first.
    upcoming: Vec<(DateTime<FixedOffset>, &'a Task<'a>)>,
    undated: Vec<&'a Task<'a>>,
    /// Newest first.
    past: Vec<(DateTime<FixedOffset>, &'a Task<'a>)>,
    zone: FixedOffset,
}

impl<'a> Timeline<'a> {
    fn new(tasks: &'a [Task<'a>], now: DateTime<FixedOffset>) -> Result<Self, RuleError> {
        let (mut upcoming, mut undated, mut past) = (Vec::new(), Vec::new(), Vec::new());
        for task in tasks.iter().filter(|task| !task.is_hidden()) {
            match task.due {
                Some(due) if deadline_passed(due, now) => past.push((due, task)),
                Some(due) => upcoming.push((due, task)),
                None => undated.push(task),
            }
        }
        upcoming.sort_by_key(|(due, task)| (*due, &task.row.meta.id));
        past.sort_by_key(|(due, task)| Reverse((*due, &task.row.meta.id)));
        Ok(Self {
            now,
            upcoming,
            undated,
            past,
            zone: jst()?,
        })
    }

    fn due_group(&self, due: DateTime<FixedOffset>) -> DueGroup {
        let today = self.now.with_timezone(&self.zone).date_naive();
        due_group(due_day(due, self.zone), today)
    }

    /// What is left to do and dated: ahead, or missed lately.
    fn today(&self) -> AssignmentGroups {
        let mut groups = AssignmentGroups::default();
        let open = |task: &Task| !task.state.is_finished() && !task.is_pinned();
        for (due, task) in self.upcoming.iter().filter(|(_, task)| open(task)) {
            groups.upcoming(self.due_group(*due)).push(task.id());
        }
        let past = self.past.iter();
        let missed = past.filter(|(due, task)| open(task) && missed_lately(*due, self.now));
        groups.past_recent_ids = ids(missed.map(|(_, task)| *task));

        // Pinned work stays on Today until it is finished or unpinned.
        let dated = self
            .upcoming
            .iter()
            .chain(&self.past)
            .map(|(_, task)| *task);
        let shown = dated.chain(self.undated.iter().copied());
        let pinned = shown.filter(|task| task.is_pinned() && !task.state.is_finished());
        groups.pinned_ids = by_deadline(pinned);
        groups
    }

    /// Every assignment, finished ones too. Past work is not pinned here.
    fn record(&self) -> AssignmentGroups {
        let mut groups = AssignmentGroups::default();
        for (due, task) in &self.upcoming {
            let group = if task.is_pinned() {
                &mut groups.pinned_ids
            } else {
                groups.upcoming(self.due_group(*due))
            };
            group.push(task.id());
        }
        for task in &self.undated {
            let group = if task.is_pinned() {
                &mut groups.pinned_ids
            } else {
                &mut groups.undated_ids
            };
            group.push(task.id());
        }
        let recent_since = self.now - Duration::days(RECORD_RECENT_DAYS);
        for (due, task) in &self.past {
            let group = if *due >= recent_since {
                &mut groups.past_recent_ids
            } else {
                &mut groups.past_earlier_ids
            };
            group.push(task.id());
        }
        groups
    }
}

/// Each course's unfinished work with the nearest deadline ahead.
fn nearest_by_course(tasks: &[Task], now: DateTime<FixedOffset>) -> BTreeMap<String, String> {
    let mut nearest = BTreeMap::<&str, (DateTime<FixedOffset>, String)>::new();
    let shown = tasks.iter().filter(|task| !task.is_hidden());
    for task in shown.filter(|task| !task.state.is_finished()) {
        let Some(due) = task.due.filter(|due| !deadline_passed(*due, now)) else {
            continue;
        };
        let course = task.row.course_id.as_str();
        if nearest.get(course).is_none_or(|(found, _)| due < *found) {
            nearest.insert(course, (due, task.id()));
        }
    }
    let ids = nearest.into_iter();
    ids.map(|(course, (_, id))| (course.to_owned(), id))
        .collect()
}

/// The record of each quarter's courses. Only the current quarter folds its
/// older deadlines.
fn record_by_term(
    workspace: &Workspace,
    tasks: &[Task],
    record: &AssignmentGroups,
) -> BTreeMap<String, AssignmentGroups> {
    let rows = tasks.iter().map(|task| task.row);
    let course_of: HashMap<_, _> = rows
        .map(|row| (row.meta.id.as_str(), &row.course_id))
        .collect();
    let by_term = course_ids_by_term(workspace).into_iter();
    by_term
        .map(|(term, courses)| {
            let of_term = |id: &str| course_of.get(id).is_some_and(|id| courses.contains(*id));
            let mut groups = record.filtered(of_term);
            if term != workspace.current_term {
                groups.past_recent_ids.append(&mut groups.past_earlier_ids);
            }
            (term, groups)
        })
        .collect()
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
        CountdownTone::Past
    } else if seconds < 86_400 {
        CountdownTone::Urgent
    } else if seconds < 259_200 {
        CountdownTone::Soon
    } else {
        CountdownTone::Normal
    };
    TaskDeadlineView {
        at: due.to_rfc3339(),
        state: if elapsed {
            DeadlineState::Overdue
        } else {
            DeadlineState::Remaining
        },
        units,
        countdown_tone: tone,
        next_change_at: next.map(|at| at.to_utc().to_rfc3339()),
    }
}
