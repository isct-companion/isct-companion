use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

use super::today::jst;
use super::{array, parse_timestamp, text, visible, ScheduleError};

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

/// Assignments grouped for a list: what is pinned, then upcoming work by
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
    /// Every id the groups list, hidden ones included.
    #[cfg(test)]
    pub(crate) fn ids(&self) -> impl Iterator<Item = &String> {
        [
            &self.pinned_ids,
            &self.due_this_week_ids,
            &self.later_ids,
            &self.undated_ids,
            &self.past_recent_ids,
            &self.past_earlier_ids,
            &self.hidden_ids,
        ]
        .into_iter()
        .flatten()
    }

    pub(super) fn filtered(&self, keep: impl Fn(&str) -> bool) -> Self {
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
    /// Upcoming unsubmitted assignments, in deadline order.
    pub pending_ids: Vec<String>,
    /// Work to attend to across all quarters.
    pub today: AssignmentGroups,
    /// All visible assignment records, including hidden and submitted work.
    pub record: AssignmentGroups,
    /// Each quarter's record (`AssignmentTerms`): whatever `record` lists is
    /// in at least one.
    pub by_term: BTreeMap<String, AssignmentGroups>,
    /// Deadlines the person added without a course (その他), kept out of
    /// `today` and `record`: completing one deletes it, and a day after it is
    /// due it is gone. One with a course is that course's work, like the rest.
    pub other: AssignmentGroups,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum AssignmentState {
    Open,
    Overdue,
    Closed,
    Submitted,
    Graded,
}

impl AssignmentState {
    pub(crate) fn is_submitted(self) -> bool {
        matches!(self, Self::Submitted | Self::Graded)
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

/// A deadline the person added (`workspace::save_custom_deadline`), not an
/// LMS assignment.
pub(crate) fn is_custom_assignment(row: &Value) -> bool {
    row.get("custom").and_then(Value::as_bool) == Some(true)
}

/// A deadline the person added that names a course still in the workspace:
/// it is that course's work, listed with its assignments.
fn course_deadline(row: &Value, known_courses: &HashSet<&str>) -> bool {
    is_custom_assignment(row) && text(row, "courseId").is_some_and(|id| known_courses.contains(id))
}

fn known_courses(workspace: &Value) -> HashSet<&str> {
    array(workspace, "courses")
        .iter()
        .filter(|row| visible(row))
        .filter_map(|row| text(row, "id"))
        .collect()
}

/// A deadline the person added for no course of theirs (その他): completing
/// it deletes it.
pub(crate) fn is_other_deadline(workspace: &Value, row: &Value) -> bool {
    is_custom_assignment(row) && !course_deadline(row, &known_courses(workspace))
}

/// An assignment's deadline; none without one, or with one that is no
/// timestamp.
pub(crate) fn due_at(row: &Value) -> Option<DateTime<FixedOffset>> {
    parse_timestamp(text(row, "dueAt")?).ok()
}

/// Whether a deadline is over: from its own instant on, which is also when
/// Core wakes to move the work (`assignment_boundaries`).
pub(crate) fn deadline_passed(due: DateTime<FixedOffset>, now: DateTime<FixedOffset>) -> bool {
    due <= now
}

pub(crate) fn assignment_state(row: &Value, now: DateTime<FixedOffset>) -> AssignmentState {
    if let Some(state) = assignment_completion(row) {
        return state;
    }
    if due_at(row).is_some_and(|due| deadline_passed(due, now)) {
        // The person's own deadline stays to do until they complete it.
        if is_custom_assignment(row)
            || row.get("acceptsSubmission").and_then(Value::as_bool) == Some(true)
        {
            AssignmentState::Overdue
        } else {
            AssignmentState::Closed
        }
    } else {
        AssignmentState::Open
    }
}

pub(crate) fn hand_in_availability(row: &Value, state: AssignmentState) -> HandInAvailability {
    match (text(row, "sourceUrl").filter(|url| !url.is_empty()), state) {
        (None, _) => HandInAvailability::Unavailable,
        // The person's own deadline has no LMS submission: its page opens.
        (Some(_), _) if is_custom_assignment(row) => HandInAvailability::OpenLms,
        (Some(_), AssignmentState::Open | AssignmentState::Overdue) => {
            HandInAvailability::PrepareDraft
        }
        (Some(_), _) => HandInAvailability::OpenLms,
    }
}

fn assignment_completion(row: &Value) -> Option<AssignmentState> {
    if is_custom_assignment(row) {
        return text(row, "completedAt").map(|_| AssignmentState::Submitted);
    }
    match text(row, "submission") {
        Some("graded") => Some(AssignmentState::Graded),
        Some("submitted") => Some(AssignmentState::Submitted),
        _ if text(row, "submissionStatus") == Some("submitted") => Some(AssignmentState::Submitted),
        _ => None,
    }
}

pub(crate) fn assignment_submitted(row: &Value) -> bool {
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
/// A deadline of その他 is gone a day after it is due.
const OTHER_KEPT_DAYS: i64 = 1;

/// A deadline of その他 whose day of grace is over: no list shows it any more.
/// One the person added for a course is that course's work and keeps its rules.
fn other_deadline_expired(row: &Value, now: DateTime<FixedOffset>) -> bool {
    text(row, "dueAt")
        .and_then(|at| parse_timestamp(at).ok())
        .is_some_and(|due| due + Duration::days(OTHER_KEPT_DAYS) <= now)
}

/// Whether work missed at `due` is recent enough to show today.
pub(crate) fn missed_lately(due: DateTime<FixedOffset>, now: DateTime<FixedOffset>) -> bool {
    due >= now - Duration::days(TODAY_MISSED_DAYS)
}

/// Instants at which Today can move or remove an open assignment.
pub(super) fn assignment_boundaries(
    workspace: &Value,
) -> impl Iterator<Item = DateTime<FixedOffset>> + '_ {
    let known_courses = known_courses(workspace);
    array(workspace, "assignments")
        .iter()
        .filter(|row| visible(row))
        .filter_map(move |row| {
            let due = due_at(row)?;
            let zone = jst().ok()?;
            let day = due_day(due, zone);
            let monday = monday_of(day);
            // The midnights at which the deadline enters next week, this
            // week, tomorrow and today; missed work leaves the recent list
            // just after the grace date, and a deadline of その他 leaves
            // every list a day after it is due.
            let groups = [
                monday - Duration::days(7),
                monday,
                day - Duration::days(1),
                day,
            ]
            .into_iter()
            .filter_map(move |day| start_of(day, zone));
            let gone = (is_custom_assignment(row) && !course_deadline(row, &known_courses))
                .then(|| due + Duration::days(OTHER_KEPT_DAYS));
            Some(
                groups
                    .chain([
                        due,
                        due + Duration::days(TODAY_MISSED_DAYS) + Duration::milliseconds(1),
                    ])
                    .chain(gone),
            )
        })
        .flatten()
}

pub(super) fn next_assignment_boundary(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> Option<DateTime<FixedOffset>> {
    assignment_boundaries(workspace)
        .filter(|at| *at > now)
        .min()
}

/// Whether pinned work shows in a pinned group: Today's until it is
/// submitted, the record's while its deadline is ahead or absent. The
/// grouping in [`task_view`] follows the same two rules, and a pin is offered
/// only where it shows.
pub(crate) fn shows_when_pinned(
    submitted: bool,
    due: Option<DateTime<FixedOffset>>,
    now: DateTime<FixedOffset>,
) -> bool {
    !submitted || due.is_none_or(|due| !deadline_passed(due, now))
}

pub(crate) fn task_view(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> Result<TaskView, ScheduleError> {
    let mut parsed = BTreeMap::new();
    let mut deadlines = BTreeMap::new();
    let mut states = BTreeMap::new();
    let mut availability = BTreeMap::new();
    for row in array(workspace, "assignments")
        .iter()
        .filter(|row| visible(row))
    {
        let Some(id) = text(row, "id") else { continue };
        let state = assignment_state(row, now);
        states.insert(id.to_owned(), state);
        availability.insert(id.to_owned(), hand_in_availability(row, state));
        if let Some(due) = due_at(row) {
            parsed.insert(id.to_owned(), due);
            deadlines.insert(id.to_owned(), deadline_view(due, now));
        }
    }
    let mut nearest_by_course = BTreeMap::<String, (DateTime<FixedOffset>, String)>::new();
    for row in array(workspace, "assignments")
        .iter()
        .filter(|row| visible(row) && row.get("hidden").and_then(Value::as_bool) != Some(true))
    {
        let (Some(id), Some(course), Some(due)) = (
            text(row, "id"),
            text(row, "courseId"),
            text(row, "id").and_then(|id| parsed.get(id)),
        ) else {
            continue;
        };
        if deadline_passed(*due, now) || states.get(id).is_some_and(|state| state.is_submitted()) {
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
    // Pinned work stays on Today until it is submitted or unpinned.
    let mut today_pinned = Vec::new();
    // A deadline of その他 is not course work: it lists apart, in `other`.
    let known_courses = known_courses(workspace);
    for row in array(workspace, "assignments").iter().filter(|row| {
        visible(row) && (!is_custom_assignment(row) || course_deadline(row, &known_courses))
    }) {
        let Some(id) = text(row, "id") else { continue };
        let due = parsed.get(id).copied();
        let is_hidden = row.get("hidden").and_then(Value::as_bool) == Some(true);
        let submitted = states.get(id).is_some_and(|state| state.is_submitted());
        let pinned = row.get("pinned").and_then(Value::as_bool) == Some(true);
        if is_hidden {
            hidden.push((due, id));
            continue;
        }
        if pinned && !submitted {
            today_pinned.push((due, id));
        }
        match due {
            Some(due) if deadline_passed(due, now) => past.push((due, id, submitted, pinned)),
            Some(due) => upcoming.push((due, id, submitted, pinned)),
            None => undated.push((id, pinned)),
        }
    }
    upcoming.sort_by_key(|(due, id, ..)| (*due, *id));
    for (due, id, submitted, pinned) in upcoming {
        if !submitted {
            pending_ids.push(id.into());
        }
        if pinned {
            record.pinned_ids.push(id.into());
            continue;
        }
        let groups: &mut [&mut AssignmentGroups] = if submitted {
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
    for (due, id, submitted, pinned) in past {
        if !submitted && !pinned && missed_lately(due, now) {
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
    let by_term = super::course_scope::AssignmentTerms::new(workspace)
        .index()
        .into_iter()
        .map(|(term, ids)| {
            let mut groups = record.filtered(|id| ids.contains(id));
            if Some(term.as_str()) != text(workspace, "currentTerm") {
                groups.past_recent_ids.append(&mut groups.past_earlier_ids);
            }
            (term, groups)
        })
        .collect();
    let other = other_deadlines(workspace, &known_courses, &parsed, &states, now, zone);
    Ok(TaskView {
        deadlines,
        states,
        hand_in_availability: availability,
        nearest_by_course: nearest_by_course
            .into_iter()
            .map(|(k, (_, v))| (k, v))
            .collect(),
        pending_ids,
        today,
        record,
        by_term,
        other,
    })
}

/// The deadlines the person added for no course of theirs (その他), grouped
/// like a quarter's work. Completing one deletes it, and a day after it is
/// due it is gone, done or not.
fn other_deadlines(
    workspace: &Value,
    known_courses: &HashSet<&str>,
    parsed: &BTreeMap<String, DateTime<FixedOffset>>,
    states: &BTreeMap<String, AssignmentState>,
    now: DateTime<FixedOffset>,
    zone: FixedOffset,
) -> AssignmentGroups {
    let today = now.with_timezone(&zone).date_naive();
    let mut rows: Vec<_> = array(workspace, "assignments")
        .iter()
        .filter(|row| {
            visible(row)
                && is_custom_assignment(row)
                && !course_deadline(row, known_courses)
                && !other_deadline_expired(row, now)
                && row.get("hidden").and_then(Value::as_bool) != Some(true)
        })
        .filter_map(|row| {
            let id = text(row, "id")?;
            // One completed before completing deleted it stays out of sight.
            let done = states.get(id).is_some_and(|state| state.is_submitted());
            (!done).then(|| (parsed.get(id).copied(), id))
        })
        .collect();
    // Upcoming first by deadline; past ones newest first.
    rows.sort_by_key(|(due, id)| {
        let past = due.is_some_and(|due| due <= now);
        (
            past,
            due.filter(|_| !past),
            std::cmp::Reverse(due.filter(|_| past)),
            *id,
        )
    });
    let mut groups = AssignmentGroups::default();
    for (due, id) in rows {
        let ids = match due {
            Some(due) if due <= now => &mut groups.past_recent_ids,
            Some(due) => groups.upcoming(due_group(due_day(due, zone), today)),
            None => &mut groups.undated_ids,
        };
        ids.push(id.into());
    }
    groups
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
