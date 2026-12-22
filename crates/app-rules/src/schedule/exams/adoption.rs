//! Which stored correction applies to an exam: the one under its own key, or
//! one it adopted from the row it replaced when the exam timetable changed.
use super::published::{exam_key, published_row};
use crate::schedule::school_reads::SchoolReads;
use crate::school::syllabus::course_code_key;
use crate::workspace::contracts::ScheduleOverride;
use crate::workspace::records::{array, text, visible, visible_by_id};
use crate::workspace::rows::{self, Row};
use serde_json::Value;

/// The id of a correction this exam adopted from a row that left the
/// timetable, which a save replaces with one under the exam's own key.
pub fn adopted_exam_override(workspace: &Value, school: &SchoolReads, key: &str) -> Option<String> {
    exam_row(workspace, school, key)
        .filter(|row| text(row, "targetKey") != Some(key))
        .and_then(|row| text(row, "id"))
        .map(str::to_owned)
}

/// The stored row of the correction that applies to this published exam: its
/// own, or the one it adopted from the row it replaced.
pub(super) fn exam_row<'a>(
    workspace: &'a Value,
    school: &SchoolReads,
    key: &str,
) -> Option<&'a Value> {
    stored_change(workspace, key).or_else(|| {
        let (exam, term) = published_row(school, key)?;
        let orphans = Orphans::read(workspace, school);
        let adopted = orphans.adopted_by(workspace, school, exam, &term)?;
        visible_by_id(workspace, ScheduleOverride::FIELD, &adopted.meta.id)
    })
}

pub(crate) fn existing_override(workspace: &Value, key: &str) -> Option<ScheduleOverride> {
    stored_change(workspace, key).and_then(rows::read)
}

/// The stored row of the change to `key`, for a write that keeps what it holds.
pub(super) fn stored_change<'a>(workspace: &'a Value, key: &str) -> Option<&'a Value> {
    array(workspace, ScheduleOverride::FIELD)
        .iter()
        .find(|row| visible(row) && text(row, "targetKey") == Some(key))
}

/// Corrections of published exams whose row is gone. The exam timetable names
/// a row after its date, so an exam that moves comes back under a new key;
/// its correction follows it when exactly one uncorrected row of the same
/// quarter, course code and kind remains, and otherwise reads as removed.
pub(super) struct Orphans {
    rows: Vec<(ScheduleOverride, Identity)>,
}

#[derive(PartialEq)]
struct Identity {
    term: String,
    code: String,
    kind: String,
}

impl Orphans {
    pub(super) fn read(workspace: &Value, school: &SchoolReads) -> Self {
        let rows = rows::all::<ScheduleOverride>(workspace)
            .filter(|change| {
                change.names_exam() && published_row(school, &change.target_key).is_none()
            })
            .filter_map(|change| {
                let base = change.base.as_ref()?;
                let identity = Identity {
                    term: base.term.clone(),
                    code: base.code.clone(),
                    kind: base.kind.clone(),
                };
                Some((change, identity))
            })
            .collect();
        Self { rows }
    }

    pub(super) fn adopted_by(
        &self,
        workspace: &Value,
        school: &SchoolReads,
        exam: &Value,
        term: &str,
    ) -> Option<&ScheduleOverride> {
        if self.rows.is_empty() {
            return None;
        }
        let identity = row_identity(exam, term);
        let candidates: Vec<_> = self.rows.iter().filter(|(_, id)| *id == identity).collect();
        let [(orphan, _)] = candidates.as_slice() else {
            return None;
        };
        (uncorrected_rows(workspace, school, &identity) == 1).then_some(orphan)
    }

    pub(super) fn removed(
        &self,
        workspace: &Value,
        school: &SchoolReads,
        term: &str,
    ) -> Vec<&ScheduleOverride> {
        self.rows
            .iter()
            .filter(|(_, id)| id.term == term)
            .filter(|(_, id)| {
                self.rows.iter().filter(|(_, other)| other == id).count() != 1
                    || uncorrected_rows(workspace, school, id) != 1
            })
            .map(|(change, _)| change)
            .collect()
    }
}

fn row_identity(exam: &Value, term: &str) -> Identity {
    Identity {
        term: term.into(),
        code: course_code_key(text(exam, "courseCode").unwrap_or_default()),
        kind: if text(exam, "kind") == Some("class") {
            "class"
        } else {
            "exam"
        }
        .into(),
    }
}

fn uncorrected_rows(workspace: &Value, school: &SchoolReads, identity: &Identity) -> usize {
    school
        .exams
        .of(&identity.term)
        .filter(|exam| {
            row_identity(exam, &identity.term) == *identity
                && stored_change(workspace, exam_key(exam)).is_none()
        })
        .count()
}
