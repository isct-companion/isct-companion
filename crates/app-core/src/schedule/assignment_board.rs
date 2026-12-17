//! Assignment timelines resolved to rows for native lists and widgets.
use super::reminders::reminder_term;
use super::tasks::{task_view, AssignmentGroups, HandInAvailability};
use super::today::{deadline_item_with_course, jst, DeadlineItem};
use super::{array, display_color, text, visible, ScheduleError};
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// `AssignmentGroups` with each id resolved to its row.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct DeadlineGroups {
    pub pinned: Vec<DeadlineItem>,
    pub due_today: Vec<DeadlineItem>,
    pub due_tomorrow: Vec<DeadlineItem>,
    pub due_this_week: Vec<DeadlineItem>,
    pub due_next_week: Vec<DeadlineItem>,
    pub later: Vec<DeadlineItem>,
    pub undated: Vec<DeadlineItem>,
    pub past_recent: Vec<DeadlineItem>,
    pub past_earlier: Vec<DeadlineItem>,
    pub hidden: Vec<DeadlineItem>,
}

impl DeadlineGroups {
    pub(super) fn into_open(self) -> impl Iterator<Item = DeadlineItem> {
        [
            self.pinned,
            self.due_today,
            self.due_tomorrow,
            self.due_this_week,
            self.due_next_week,
            self.later,
            self.undated,
            self.past_recent,
        ]
        .into_iter()
        .flatten()
    }
}

/// Global Today, the requested archive, and current-quarter hand-in targets.
/// The deadlines the person added for no course come apart, in `other`
/// (`TaskView::other`).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AssignmentBoard {
    pub hand_in: DeadlineGroups,
    pub today: DeadlineGroups,
    pub record: DeadlineGroups,
    pub other: DeadlineGroups,
    /// The courses a deadline the person adds can name: the current
    /// quarter's. A course page adds one for its own course, of any quarter.
    pub course_choices: Vec<DeadlineCourse>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct DeadlineCourse {
    pub course_id: String,
    pub title: String,
    pub color: String,
}

fn course_choices(workspace: &Value, term: &str) -> Vec<DeadlineCourse> {
    super::scheduled_courses(workspace, term)
        .iter()
        .filter_map(|course| {
            Some(DeadlineCourse {
                course_id: text(course, "id")?.into(),
                title: text(course, "title").unwrap_or_default().into(),
                color: display_color(course),
            })
        })
        .collect()
}

/// The same assignment can occur in Today, the archive and the draft picker.
fn item_lookup(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> impl Fn(&str) -> Option<DeadlineItem> + '_ {
    let index = |field| {
        array(workspace, field)
            .iter()
            .filter(|row| visible(row))
            .filter_map(|row| Some((text(row, "id")?, row)))
            .collect::<HashMap<_, _>>()
    };
    let assignments = index("assignments");
    let courses = index("courses");
    move |id| {
        let row = assignments.get(id)?;
        let course = text(row, "courseId").and_then(|id| courses.get(id).copied());
        deadline_item_with_course(row, course, now)
    }
}

fn deadline_groups(
    groups: &AssignmentGroups,
    item: &impl Fn(&str) -> Option<DeadlineItem>,
) -> DeadlineGroups {
    let rows =
        |ids: &[String]| -> Vec<DeadlineItem> { ids.iter().filter_map(|id| item(id)).collect() };
    DeadlineGroups {
        pinned: rows(&groups.pinned_ids),
        due_today: rows(&groups.due_today_ids),
        due_tomorrow: rows(&groups.due_tomorrow_ids),
        due_this_week: rows(&groups.due_this_week_ids),
        due_next_week: rows(&groups.due_next_week_ids),
        later: rows(&groups.later_ids),
        undated: rows(&groups.undated_ids),
        past_recent: rows(&groups.past_recent_ids),
        past_earlier: rows(&groups.past_earlier_ids),
        hidden: rows(&groups.hidden_ids),
    }
}

pub(super) fn open_assignment_groups(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> Result<DeadlineGroups, ScheduleError> {
    let view = task_view(workspace, now)?;
    let mut groups = view.today;
    // Widgets list the person's その他 deadlines with the rest.
    let other = view.other;
    let by_due = |ids: &mut Vec<String>, more: Vec<String>, newest_first: bool| {
        ids.extend(more);
        ids.sort_by_key(|id| {
            view.deadlines
                .get(id)
                .and_then(|deadline| super::parse_timestamp(&deadline.at).ok())
        });
        if newest_first {
            ids.reverse();
        }
    };
    by_due(&mut groups.due_today_ids, other.due_today_ids, false);
    by_due(&mut groups.due_tomorrow_ids, other.due_tomorrow_ids, false);
    by_due(
        &mut groups.due_this_week_ids,
        other.due_this_week_ids,
        false,
    );
    by_due(
        &mut groups.due_next_week_ids,
        other.due_next_week_ids,
        false,
    );
    by_due(&mut groups.later_ids, other.later_ids, false);
    by_due(&mut groups.past_recent_ids, other.past_recent_ids, true);
    groups.undated_ids.extend(other.undated_ids);
    Ok(deadline_groups(&groups, &item_lookup(workspace, now)))
}

pub(crate) fn assignment_board(
    workspace: &Value,
    now: DateTime<FixedOffset>,
    term: Option<String>,
) -> Result<AssignmentBoard, ScheduleError> {
    let now = now.with_timezone(&jst()?);
    let mut view = task_view(workspace, now)?;
    let hand_in = text(workspace, "currentTerm")
        .and_then(|term| view.by_term.get(term))
        .map(|groups| {
            let mut available = groups.filtered(|id| {
                view.hand_in_availability.get(id) == Some(&HandInAvailability::PrepareDraft)
            });
            available.hidden_ids.clear();
            available
                .past_recent_ids
                .append(&mut available.past_earlier_ids);
            available
        })
        .unwrap_or_default();
    let record = match term {
        Some(term) => view.by_term.remove(&term).unwrap_or_default(),
        None => view.record,
    };
    let item = item_lookup(workspace, now);
    Ok(AssignmentBoard {
        today: deadline_groups(&view.today, &item),
        record: deadline_groups(&record, &item),
        hand_in: deadline_groups(&hand_in, &item),
        other: deadline_groups(&view.other, &item),
        course_choices: course_choices(workspace, &reminder_term(workspace)),
    })
}
