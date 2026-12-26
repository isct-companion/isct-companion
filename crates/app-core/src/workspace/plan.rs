//! The plan a person drafts in the planner. Every edit goes through
//! `edit_plan`, which keeps what it changed so Undo and Redo can take it back
//! and bring it again, step by step, for this session.

use super::*;
use app_local::store::RowChange;
use app_rules::schedule::course_scope::PlanState;
use app_rules::workspace::records::content_value;

/// One change to the draft plan.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PlanEdit {
    /// Plans catalog courses in a term, and in their other quarters.
    Add {
        term_id: String,
        offerings: Vec<OfferingRef>,
        /// The year of study on screen when they were picked, whichever
        /// year they go to: each is a class of the timetable that year is
        /// planned from, or is picked again (`serves`).
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        picked_in: Option<i32>,
    },
    /// Takes courses' drafts out of the year of `term_id`.
    Remove {
        course_ids: Vec<String>,
        term_id: String,
    },
    /// Swaps a draft for another class of it, or for the same class in the
    /// year of `to_term_id`. Another class keeps its state; another year
    /// keeps only a candidate, and anything else starts there as a new draft
    /// of its quarter does.
    Replace {
        course_id: String,
        term_id: String,
        offering_id: String,
        to_term_id: String,
    },
    /// Chooses a draft in the year of `term_id`, keeps it as a candidate, or
    /// marks it attended without registering.
    Mark {
        course_id: String,
        term_id: String,
        state: PlanState,
        /// Chosen, the other classes of its course the person confirmed it
        /// sets aside (`YearPlan::sets_aside`). When the year's plan now
        /// names others, nothing changes and the person chooses again.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        sets_aside: Option<Vec<String>>,
    },
    /// Makes trial drafts of the year of `term_id`, planned from an earlier
    /// year's syllabus, drafts of their own year's classes: each keeps its
    /// state and note, as another class does.
    Adopt {
        term_id: String,
        drafts: Vec<AdoptedDraft>,
    },
}

/// A catalog class to plan, by its offering id: Core reads the rest from the
/// stored syllabus, so whatever else a caller sends is ignored.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
pub struct OfferingRef {
    pub id: String,
}

/// A trial draft and the class of its own year it becomes.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AdoptedDraft {
    pub course_id: String,
    pub offering_id: String,
}

/// What Undo and Redo in the planner would take back or bring again: each
/// the step's number, or `None` when there is nothing.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct PlanHistoryState {
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub undo: Option<u64>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub redo: Option<u64>,
}

/// How many steps Undo can go back.
const KEPT: usize = 50;

/// The rows an edit is taken back by: the drafts and the notes on their
/// courses. A course's catalog description stays, as other drafts can share it.
const TRACKED: [&str; 2] = ["plan_items", "course_overrides"];

#[derive(Clone, Default)]
pub(super) struct PlanHistory {
    last: u64,
    undo: Vec<PlanStep>,
    redo: Vec<PlanStep>,
}

#[derive(Clone)]
struct PlanStep {
    id: u64,
    /// Each row once: as it was before the step and as the step left it.
    changes: Vec<RowChange>,
}

impl PlanHistory {
    pub(super) fn state(&self) -> PlanHistoryState {
        PlanHistoryState {
            undo: self.undo.last().map(|step| step.id),
            redo: self.redo.last().map(|step| step.id),
        }
    }

    /// The step recorded since `before`, an earlier copy of this history:
    /// only a plan edit that changed something records one.
    pub(super) fn recorded_since(&self, before: &Self) -> Option<u64> {
        (self.last != before.last).then_some(self.last)
    }

    /// Drops every step, once one no longer matches what is stored.
    pub(super) fn forget(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    fn push(&mut self, changes: Vec<RowChange>) {
        if changes.is_empty() {
            return;
        }
        self.last += 1;
        self.undo.push(PlanStep { id: self.last, changes });
        if self.undo.len() > KEPT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
}

pub(super) fn edit_plan(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    edit: PlanEdit,
    history: &mut PlanHistory,
) -> Result<(), DataError> {
    let mark = write.journal_mark();
    match edit {
        PlanEdit::Add { term_id, offerings, picked_in } => {
            let ids = offerings.iter().map(|offering| offering.id.as_str());
            add_catalog_courses(write, current, (&term_id, picked_in), ids)?;
        }
        PlanEdit::Remove { course_ids, term_id } => {
            let removed = remove_course_plans_from_term(write, current, &course_ids, &term_id)?;
            forget_unplaced_notes(write, current, &course_ids, &removed)?;
        }
        PlanEdit::Replace {
            course_id,
            term_id,
            offering_id,
            to_term_id,
        } => {
            let (from, to) = ((&*course_id, &*term_id), (&*offering_id, &*to_term_id));
            check_replacement(write, current, from, to)?;
            replace_catalog_plan(write, current, from, to)?;
        }
        PlanEdit::Mark {
            course_id,
            term_id,
            state,
            sets_aside,
        } => mark_course_plans(write, current, &course_id, &term_id, state, sets_aside.as_deref())?,
        PlanEdit::Adopt { term_id, drafts } => {
            for draft in drafts {
                adopt_trial_plan(write, current, &term_id, draft)?;
            }
        }
    }
    history.push(collapse(write.changes_since(mark)));
    Ok(())
}

/// Takes back the last step (`back`) or brings back the last one taken back.
/// `step` names the one the person means, when they act on a particular edit.
pub(super) fn step_plan(
    write: &WorkspaceWrite<'_, '_>,
    history: &mut PlanHistory,
    back: bool,
    step: Option<u64>,
) -> Result<(), DataError> {
    let (from, to) = if back {
        (&mut history.undo, &mut history.redo)
    } else {
        (&mut history.redo, &mut history.undo)
    };
    let gone = || DataError::InvalidInput("this change can no longer be undone".into());
    let top = from
        .pop()
        .filter(|top| step.is_none_or(|id| id == top.id))
        .ok_or_else(gone)?;
    let mark = write.journal_mark();
    for change in top.changes.iter().rev() {
        // Undo and Redo write new revisions, so a row is judged by content.
        let stored = write
            .row(&change.table, &change.id)?
            .filter(|stored| same_row(stored, &change.after))
            .ok_or_else(|| {
                DataError::conflict("the plan has changed since, so this can no longer be undone")
            })?;
        let expected = revision(&stored);
        match &change.before {
            Some(before) if is_live(before) => {
                write.put(&change.table, before.clone(), expected)?;
            }
            _ => {
                write.delete(&change.table, &change.id, expected)?;
            }
        }
    }
    to.push(PlanStep {
        id: top.id,
        changes: collapse(write.changes_since(mark)),
    });
    Ok(())
}

/// One entry per tracked row, from its first state to its last, without the
/// rows that end as they began.
fn collapse(changes: Vec<RowChange>) -> Vec<RowChange> {
    let mut rows: Vec<RowChange> = Vec::new();
    for change in changes {
        if !TRACKED.contains(&change.table.as_str()) {
            continue;
        }
        match rows
            .iter_mut()
            .find(|row| row.table == change.table && row.id == change.id)
        {
            Some(row) => row.after = change.after,
            None => rows.push(change),
        }
    }
    rows.retain(|row| match &row.before {
        Some(before) => !same_row(before, &row.after),
        None => is_live(&row.after),
    });
    rows
}

/// Whether two copies of a row say the same, whatever their revisions; any
/// two deleted copies do.
fn same_row(left: &Value, right: &Value) -> bool {
    match (is_live(left), is_live(right)) {
        (true, true) => content_value(left) == content_value(right),
        (live, other) => live == other && !live,
    }
}
