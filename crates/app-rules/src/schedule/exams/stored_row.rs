//! Where every change to an exam starts and ends: the exam as published, the
//! row that keeps what the person already stored, and whether anything
//! personal is left to store. Nothing here writes the row.
use super::adoption::{effective_change, own_row};
use super::correction::{base_record, base_schedule, removed_view};
use super::published::{published_row, source_view_with, TermCourses};
use super::view::ExamView;
use crate::error::RuleError;
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::contracts::{ScheduleChange, TargetKind, Workspace};
use crate::workspace::periods::teaching_periods;

/// The exam as published, before the user's corrections: a row of the
/// timetable, or the last published facts of a corrected exam that left it.
/// None when `key` names no exam, such as a class session.
pub(super) fn published_source<'a>(
    workspace: &'a Workspace,
    school: &SchoolReads,
    key: &str,
) -> Result<Option<(ExamView, TermCourses<'a>)>, RuleError> {
    if let Some((exam, term)) = published_row(school, key) {
        let courses = TermCourses::new(workspace, &term);
        let view = source_view_with(
            &school.rooms,
            exam,
            &term,
            &teaching_periods(workspace).unwrap_or_default(),
            &courses,
        );
        return Ok(Some((view, courses)));
    }
    let change = own_row(workspace, key).map(|row| &row.change);
    let change = change.filter(|change| change.names_exam());
    Ok(change.and_then(|change| {
        let term = &change.base.as_ref()?.term;
        let courses = TermCourses::new(workspace, term);
        let view = removed_view(change, &school.rooms, term, &courses)?;
        Some((view, courses))
    }))
}

/// Identity and the existing personal fields. The recorded
/// published schedule stays until the user edits the schedule itself, so a
/// conflict outlives marking or linking the exam.
pub(super) fn override_base(
    workspace: &Workspace,
    school: &SchoolReads,
    source: &ExamView,
) -> ScheduleChange {
    let stored = effective_change(workspace, school, &source.key).map(|row| &row.change);
    let base = stored.and_then(|change| change.base.as_ref());
    let schedule = base.map_or_else(|| source.source.clone(), base_schedule);
    let stored = stored.cloned().unwrap_or_default();
    ScheduleChange {
        target_key: source.key.clone(),
        target_kind: Some(TargetKind::Exam.into()),
        base: Some(base_record(source, &schedule)),
        hidden: false,
        exam: None,
        ..stored
    }
}

impl ScheduleChange {
    /// Takes away the person's own date, times and room of an exam.
    pub(super) fn clear_schedule(&mut self) {
        self.date = None;
        self.start_time = None;
        self.end_time = None;
        self.periods = None;
        self.room = None;
    }

    /// The correction to store, if it still says anything personal. The record
    /// write applies `ScheduleChange::validate`.
    pub(super) fn if_personal(self) -> Option<Self> {
        let says = [
            self.course_id.is_some(),
            self.mark.is_some(),
            self.date.is_some(),
            self.start_time.is_some(),
            self.end_time.is_some(),
            self.periods.is_some(),
            self.room.is_some(),
            self.title.is_some(),
        ];
        says.contains(&true).then_some(self)
    }
}
