//! Assignment timelines resolved to rows for native lists and widgets.
use crate::error::RuleError;
use crate::schedule::tasks::{
    assignment_state, deadline_view, hand_in_availability, shows_when_pinned, task_view,
    AssignmentGroups, AssignmentState, DeadlineState, HandInAvailability, TaskDeadlineView,
};
use crate::workspace::contracts::{Assignment, Course, Workspace};
use crate::workspace::dates::jst;
use crate::workspace::rows;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct DeadlineItem {
    pub assignment_id: String,
    pub course_id: Option<String>,
    pub course_title: Option<String>,
    pub color: Option<String>,
    pub title: String,
    pub due_at: Option<String>,
    pub deadline: Option<TaskDeadlineView>,
    pub pinned: bool,
    /// Whether a swipe or menu may pin or unpin it: pinning it would show it
    /// in a pinned group (hidden work shows in none), or it is pinned already.
    pub pin_offered: bool,
    /// Handed in, graded or marked done.
    pub finished: bool,
    /// Whether a menu may mark it done, or take the mark back.
    pub done_offered: bool,
    pub state: AssignmentState,
    pub hand_in_availability: HandInAvailability,
    pub hidden: bool,
    pub grade: Option<String>,
    pub source_url: Option<String>,
}

impl DeadlineItem {
    pub(crate) fn overdue(&self) -> bool {
        self.deadline
            .as_ref()
            .is_some_and(|deadline| deadline.state == DeadlineState::Overdue)
    }
}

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

/// Global Today, the requested archive, and current-quarter hand-in targets.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AssignmentBoard {
    pub hand_in: DeadlineGroups,
    pub today: DeadlineGroups,
    pub record: DeadlineGroups,
}

pub(crate) fn deadline_item(
    workspace: &Workspace,
    row: &Assignment,
    now: DateTime<FixedOffset>,
) -> DeadlineItem {
    let course = rows::by_id(&workspace.courses, &row.course_id);
    deadline_item_with_course(row, course, now)
}

pub(crate) fn deadline_item_with_course(
    row: &Assignment,
    course: Option<&Course>,
    now: DateTime<FixedOffset>,
) -> DeadlineItem {
    let due = crate::schedule::tasks::due_at(row);
    let deadline = due.map(|due| deadline_view(due, now));
    let state = assignment_state(row, now);
    let pinned = row.pinned == Some(true);
    let hidden = row.hidden == Some(true);
    DeadlineItem {
        assignment_id: row.meta.id.clone(),
        course_id: Some(row.course_id.clone()),
        course_title: course.map(|course| course.title.clone()),
        color: course.map(|course| course.color.clone()),
        title: row.title.clone(),
        due_at: deadline.as_ref().map(|deadline| deadline.at.clone()),
        deadline,
        pinned,
        pin_offered: pinned || (!hidden && shows_when_pinned(state.is_finished(), due, now)),
        finished: state.is_finished(),
        done_offered: state.done_offered(),
        state,
        hand_in_availability: hand_in_availability(row, state),
        hidden,
        grade: row.grade.clone().filter(|grade| !grade.trim().is_empty()),
        source_url: row.source_url.clone(),
    }
}

/// The same assignment can occur in Today, the archive and the draft picker.
fn item_lookup(
    workspace: &Workspace,
    now: DateTime<FixedOffset>,
) -> impl Fn(&str) -> Option<DeadlineItem> + '_ {
    let assignments: HashMap<_, _> = rows::visible(&workspace.assignments)
        .map(|row| (row.meta.id.as_str(), row))
        .collect();
    let courses: HashMap<_, _> = rows::visible(&workspace.courses)
        .map(|course| (course.meta.id.as_str(), course))
        .collect();
    move |id| {
        let row = assignments.get(id)?;
        let course = courses.get(row.course_id.as_str()).copied();
        Some(deadline_item_with_course(row, course, now))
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

/// Today's work as rows, in `TaskView::today_ids` order.
pub(crate) fn open_assignments(
    workspace: &Workspace,
    now: DateTime<FixedOffset>,
) -> Result<Vec<DeadlineItem>, RuleError> {
    let ids = task_view(workspace, now)?.today_ids;
    let item = item_lookup(workspace, now);
    Ok(ids.iter().filter_map(|id| item(id)).collect())
}

pub(crate) fn assignment_board(
    workspace: &Workspace,
    now: DateTime<FixedOffset>,
    term: Option<String>,
) -> Result<AssignmentBoard, RuleError> {
    let now = now.with_timezone(&jst()?);
    let mut view = task_view(workspace, now)?;
    let current = view.by_term.get(&workspace.current_term);
    let hand_in = current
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
