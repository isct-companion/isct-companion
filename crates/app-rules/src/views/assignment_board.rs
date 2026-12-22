//! Assignment timelines resolved to rows for native lists and widgets.
use crate::error::RuleError;
use crate::schedule::tasks::{task_view, AssignmentGroups, HandInAvailability};
use crate::views::today::{deadline_item_with_course, DeadlineItem};
use crate::workspace::contracts::Course;
use crate::workspace::dates::jst;
use crate::workspace::records::{array, text, visible};
use crate::workspace::rows;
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
    pub(crate) fn into_open(self) -> impl Iterator<Item = DeadlineItem> {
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
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AssignmentBoard {
    pub hand_in: DeadlineGroups,
    pub today: DeadlineGroups,
    pub record: DeadlineGroups,
}

/// The same assignment can occur in Today, the archive and the draft picker.
fn item_lookup(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> impl Fn(&str) -> Option<DeadlineItem> + '_ {
    let assignments: HashMap<_, _> = array(workspace, "assignments")
        .iter()
        .filter(|row| visible(row))
        .filter_map(|row| Some((text(row, "id")?, row)))
        .collect();
    let courses: HashMap<_, _> = rows::all::<Course>(workspace)
        .map(|course| (course.meta.id.clone(), course))
        .collect();
    move |id| {
        let row = assignments.get(id)?;
        let course = text(row, "courseId").and_then(|id| courses.get(id));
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

pub(crate) fn open_assignment_groups(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> Result<DeadlineGroups, RuleError> {
    let view = task_view(workspace, now)?;
    Ok(deadline_groups(&view.today, &item_lookup(workspace, now)))
}

pub(crate) fn assignment_board(
    workspace: &Value,
    now: DateTime<FixedOffset>,
    term: Option<String>,
) -> Result<AssignmentBoard, RuleError> {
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
    })
}
