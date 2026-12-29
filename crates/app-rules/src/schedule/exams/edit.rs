//! Corrections of published exams. The workspace routes marks and
//! corrections of individual class sessions through session_write.
use super::correction::base_record;
use super::link::linked_source_override;
use super::list::exam_views;
use super::stored_row::{finish_override, override_base, published_source, EXAM_SCHEDULE_FIELDS};
use super::view::ExamSchedule;
use crate::error::RuleError;
use crate::rooms::Rooms;
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::dates::parse_civil_date;
use serde_json::{Map, Value};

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
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    correction: ExamCorrection,
) -> Result<Option<Value>, RuleError> {
    let (view, _) = published_source(workspace, school, key)?.ok_or(RuleError::ExamUnavailable)?;
    let source = &view.source;
    let mut row = override_base(workspace, school, &view)?;
    for field in EXAM_SCHEDULE_FIELDS {
        row.remove(field);
    }
    row.insert("base".into(), base_record(&view, source));
    row.extend(correction_fields(source, correction, &school.rooms)?);
    finish_override(row)
}

/// Whether the form's values differ from the date, times and room the exam
/// shows. Saving unchanged values is not nothing: it settles a conflict with
/// the published timetable as the person's own, so a form saved for another
/// reason (its course link) leaves them alone (`EditExam.if_changed`).
pub fn correction_changes_exam(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    correction: &ExamCorrection,
) -> Result<bool, RuleError> {
    // A class session's values are compared where its record is written.
    let Some((source, _)) = published_source(workspace, school, key)? else {
        return Ok(true);
    };
    let shown = exam_views(workspace, school, &source.term)?
        .into_iter()
        .find(|view| view.key == key)
        .ok_or(RuleError::ExamUnavailable)?;
    let differs = |form: &Option<String>, shown: Option<&str>| {
        filled(form.clone()) != filled(shown.map(str::to_owned))
    };
    Ok(differs(&correction.date, Some(&shown.date))
        || differs(&correction.start_time, shown.start_time.as_deref())
        || differs(&correction.end_time, shown.end_time.as_deref())
        || !school
            .rooms
            .table()
            .same(correction.room.as_deref().unwrap_or_default(), &shown.room))
}

/// The differences from the published exam schedule.
fn correction_fields(
    source: &ExamSchedule,
    correction: ExamCorrection,
    rooms: &Rooms,
) -> Result<Map<String, Value>, RuleError> {
    let mut row = Map::new();
    if let Some(date) = filled(correction.date).filter(|date| *date != source.date) {
        parse_civil_date(&date)?;
        row.insert("date".into(), date.into());
    }
    match (filled(correction.start_time), filled(correction.end_time)) {
        (None, None) => {}
        (Some(start), Some(end)) => {
            if (Some(&start), Some(&end)) != (source.start_time.as_ref(), source.end_time.as_ref())
            {
                row.insert("startTime".into(), start.into());
                row.insert("endTime".into(), end.into());
            }
        }
        _ => return Err(RuleError::InvalidInput("Enter both a start and an end time.".into())),
    }
    let own = |room: &String| !rooms.table().same(room, &source.room);
    if let Some(room) = filled(correction.room).filter(own) {
        row.insert("room".into(), room.into());
    }
    Ok(row)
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
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    mark: &str,
) -> Result<Option<Value>, RuleError> {
    if !matches!(mark, "exam" | "quiz" | "cancelled" | "class") {
        return Err(RuleError::InvalidInput(
            "Mark a session as an exam, a quiz, cancelled or a normal class.".into(),
        ));
    }
    let (source, _) =
        published_source(workspace, school, key)?.ok_or(RuleError::ExamUnavailable)?;
    let mut row = override_base(workspace, school, &source)?;
    row.remove("mark");
    if mark == "cancelled" || mark != source.kind || source.status == "cancelled" {
        row.insert("mark".into(), mark.into());
    }
    finish_override(row)
}

/// Unlink a published exam from the person's course. Search still finds it.
pub fn removed_exam_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
) -> Result<Option<Value>, RuleError> {
    let (source, _) =
        published_source(workspace, school, key)?.ok_or(RuleError::ExamUnavailable)?;
    linked_source_override(workspace, school, &source, None)
}
