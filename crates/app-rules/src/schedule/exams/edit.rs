//! Corrections of published exams. The workspace routes marks and
//! corrections of individual class sessions through session_write.
use super::correction::base_record;
use super::link::linked_source_override;
use super::list::exam_views;
use super::stored_row::{override_base, published_source};
use super::view::ExamSchedule;
use crate::error::RuleError;
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::contracts::{ScheduleChange, Workspace};
use crate::workspace::dates::parse_civil_date;

/// Values from the exam form. An empty or source-equal field follows the
/// published record.
#[derive(Clone, Debug, Default)]
pub struct ExamCorrection {
    pub date: Option<String>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub room: Option<String>,
}

/// The stored correction after replacing the exam's date, time and room
/// corrections, or `None` when nothing personal remains. Saving records the
/// published facts it corrects, so a later change to them reads as a conflict.
pub fn corrected_exam_override(
    workspace: &Workspace,
    school: &SchoolReads,
    key: &str,
    correction: ExamCorrection,
) -> Result<Option<ScheduleChange>, RuleError> {
    let (view, _) = published_source(workspace, school, key)?.ok_or(RuleError::ExamUnavailable)?;
    let source = &view.source;
    let mut change = override_base(workspace, school, &view);
    change.clear_schedule();
    change.base = Some(base_record(&view, source));
    correct(&mut change, source, correction)?;
    Ok(change.if_personal())
}

/// Whether the form's values differ from the date, times and room the exam
/// shows. Saving unchanged values is not nothing: it settles a conflict with
/// the published timetable as the person's own, so a form saved for another
/// reason (its course link) leaves them alone (`EditExam.if_changed`).
pub fn correction_changes_exam(
    workspace: &Workspace,
    school: &SchoolReads,
    key: &str,
    correction: &ExamCorrection,
) -> bool {
    let Some(shown) = published_source(workspace, school, key)
        .ok()
        .flatten()
        .and_then(|(source, _)| {
            exam_views(workspace, school, &source.term)
                .into_iter()
                .find(|view| view.key == key)
        })
    else {
        return true;
    };
    let differs = |form: &Option<String>, shown: Option<&str>| {
        filled(form.clone()) != filled(shown.map(str::to_owned))
    };
    differs(&correction.date, Some(&shown.date))
        || differs(&correction.start_time, shown.start_time.as_deref())
        || differs(&correction.end_time, shown.end_time.as_deref())
        || differs(&correction.room, Some(&shown.room))
}

/// Puts what differs from the published exam schedule on `change`.
fn correct(
    change: &mut ScheduleChange,
    source: &ExamSchedule,
    correction: ExamCorrection,
) -> Result<(), RuleError> {
    if let Some(date) = filled(correction.date).filter(|date| *date != source.date) {
        parse_civil_date(&date)?;
        change.date = Some(date);
    }
    match (filled(correction.start_time), filled(correction.end_time)) {
        (None, None) => {}
        (Some(start), Some(end)) => {
            if (Some(&start), Some(&end)) != (source.start_time.as_ref(), source.end_time.as_ref())
            {
                change.start_time = Some(start);
                change.end_time = Some(end);
            }
        }
        _ => return Err(RuleError::InvalidInput("Enter both a start and an end time.".into())),
    }
    change.room = filled(correction.room).filter(|room| *room != source.room);
    Ok(())
}

fn filled(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// The stored override after the user marks a published exam. A mark
/// that agrees with its published source is dropped so later changes to the
/// exam timetable or teaching calendar still reach it.
pub fn marked_session_override(
    workspace: &Workspace,
    school: &SchoolReads,
    key: &str,
    mark: &str,
) -> Result<Option<ScheduleChange>, RuleError> {
    if !matches!(mark, "exam" | "quiz" | "cancelled" | "class") {
        return Err(RuleError::InvalidInput(
            "Mark a session as an exam, a quiz, cancelled or a normal class.".into(),
        ));
    }
    let (source, _) =
        published_source(workspace, school, key)?.ok_or(RuleError::ExamUnavailable)?;
    let mut change = override_base(workspace, school, &source);
    let differs = mark == "cancelled" || mark != source.kind || source.status == "cancelled";
    change.mark = differs.then(|| mark.to_owned());
    Ok(change.if_personal())
}

/// Unlink a published exam from the person's course. Search still finds it.
pub fn removed_exam_override(
    workspace: &Workspace,
    school: &SchoolReads,
    key: &str,
) -> Result<Option<ScheduleChange>, RuleError> {
    let (source, _) =
        published_source(workspace, school, key)?.ok_or(RuleError::ExamUnavailable)?;
    Ok(linked_source_override(workspace, school, &source, None))
}
