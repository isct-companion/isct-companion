//! Which stored correction applies to an exam: the one under its own key, or
//! one it adopted from the row it replaced when the exam timetable changed.
use super::published::published_row;
use crate::schedule::school_reads::SchoolReads;
use crate::school::syllabus::course_code_key;
use crate::workspace::contracts::{Exam, ScheduleChange, ScheduleOverride, Workspace};
use crate::workspace::rows;
use std::collections::HashMap;

/// The stored change that applies to a class session or an exam: the one under
/// its key, or the one a published exam adopted from the row it replaced. Every
/// write and every undo starts from it, so they reach the row the screens show.
pub fn effective_change<'a>(
    workspace: &'a Workspace,
    school: &SchoolReads,
    key: &str,
) -> Option<&'a ScheduleOverride> {
    own_row(workspace, key).or_else(|| {
        let (exam, term) = published_row(school, key)?;
        Orphans::read(workspace, school).adopted_by(workspace, school, exam, &term)
    })
}

/// The stored row of every change by the key it names, for a list that looks
/// up each of its exams (`own_row`).
pub(super) fn stored_changes(workspace: &Workspace) -> HashMap<&str, &ScheduleChange> {
    let mut changes = HashMap::new();
    for row in rows::visible(&workspace.schedule_overrides) {
        let change = &row.change;
        changes.entry(change.target_key.as_str()).or_insert(change);
    }
    changes
}

/// The change stored under `key` itself.
pub(crate) fn own_row<'a>(workspace: &'a Workspace, key: &str) -> Option<&'a ScheduleOverride> {
    rows::visible(&workspace.schedule_overrides).find(|row| row.change.target_key == key)
}

/// Corrections of published exams whose row is gone. The exam timetable names
/// a row after its date, so an exam that moves comes back under a new key;
/// its correction follows it when exactly one uncorrected row of the same
/// quarter, course code and kind remains, and otherwise reads as removed.
pub(super) struct Orphans<'a> {
    rows: Vec<(&'a ScheduleOverride, Identity)>,
}

#[derive(PartialEq)]
struct Identity {
    term: String,
    code: String,
    kind: String,
}

impl<'a> Orphans<'a> {
    pub(super) fn read(workspace: &'a Workspace, school: &SchoolReads) -> Self {
        let rows = rows::visible(&workspace.schedule_overrides)
            .filter(|ScheduleOverride { change, .. }| {
                change.names_exam() && published_row(school, &change.target_key).is_none()
            })
            .filter_map(|row| {
                let base = row.change.base.as_ref()?;
                let identity = Identity {
                    term: base.term.clone(),
                    code: base.code.clone(),
                    kind: base.kind.clone(),
                };
                Some((row, identity))
            })
            .collect();
        Self { rows }
    }

    /// Whether one of them may belong to an exam of `term`.
    pub(super) fn any_in(&self, term: &str) -> bool {
        self.rows.iter().any(|(_, id)| id.term == term)
    }

    pub(super) fn adopted_by(
        &self,
        workspace: &Workspace,
        school: &SchoolReads,
        exam: &Exam,
        term: &str,
    ) -> Option<&'a ScheduleOverride> {
        if self.rows.is_empty() {
            return None;
        }
        let identity = row_identity(exam, term);
        let candidates: Vec<_> = self.rows.iter().filter(|(_, id)| *id == identity).collect();
        let [(orphan, _)] = candidates.as_slice() else {
            return None;
        };
        (uncorrected_rows(workspace, school, &identity) == 1).then_some(*orphan)
    }

    pub(super) fn removed(
        &self,
        workspace: &Workspace,
        school: &SchoolReads,
        term: &str,
    ) -> Vec<&'a ScheduleChange> {
        self.rows
            .iter()
            .filter(|(_, id)| id.term == term)
            .filter(|(_, id)| {
                self.rows.iter().filter(|(_, other)| other == id).count() != 1
                    || uncorrected_rows(workspace, school, id) != 1
            })
            .map(|(row, _)| &row.change)
            .collect()
    }
}

fn row_identity(exam: &Exam, term: &str) -> Identity {
    Identity {
        term: term.into(),
        code: course_code_key(&exam.course_code),
        kind: exam.row_kind().into(),
    }
}

fn uncorrected_rows(workspace: &Workspace, school: &SchoolReads, identity: &Identity) -> usize {
    school
        .exams
        .of(&identity.term)
        .filter(|exam| {
            row_identity(exam, &identity.term) == *identity
                && own_row(workspace, exam.key()).is_none()
        })
        .count()
}
