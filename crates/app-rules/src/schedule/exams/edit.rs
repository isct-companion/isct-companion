//! What the person changes about an exam or a class session — its date, time
//! and room, its mark, its removal — as the stored row each change becomes.
use super::adoption::{effective_change, StoredChange};
use super::correction::base_record;
use super::link::linked_source_override;
use super::list::exam_views;
use super::marked_class::{session_exam_view, session_term};
use super::stored_row::{
    finish_override, override_base, published_source, session_override_base, unmarked,
    EXAM_SCHEDULE_FIELDS,
};
use super::view::ExamSchedule;
use crate::error::RuleError;
use crate::schedule::class_room::no_class;
use crate::schedule::occurrence::{session_with, CourseSessions};
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::dates::parse_civil_date;
use serde_json::{json, Map, Value};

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
    let Some((view, _)) = published_source(workspace, school, key)? else {
        return corrected_session_override(workspace, school, key, correction);
    };
    let source = &view.source;
    let mut row = override_base(workspace, school, &view)?;
    for field in EXAM_SCHEDULE_FIELDS {
        row.remove(field);
    }
    row.insert("base".into(), base_record(&view, source));
    row.extend(correction_fields(source, correction)?);
    finish_override(row)
}

/// The same form for a class session the user marked as an exam or quiz: the
/// fields move that session, and the mark stays.
fn corrected_session_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    correction: ExamCorrection,
) -> Result<Option<Value>, RuleError> {
    let stored = effective_change(workspace, school, key)?;
    let view = stored
        .as_ref()
        .and_then(|StoredChange { change, .. }| {
            let term = session_term(workspace, change)?;
            let sessions = CourseSessions::new(workspace, &school.rooms, &term).ok()?;
            session_exam_view(&sessions, &term, change)
        })
        .ok_or(RuleError::ExamUnavailable)?;
    let source = &view.source;
    let mut row = session_override_base(stored.as_ref(), key);
    row.insert("mark".into(), view.kind.into());
    // The exam's own fields, never the class's: unmarking or deleting the
    // exam must leave the class where it was.
    let exam = correction_fields(source, correction)?;
    row.insert("exam".into(), Value::Object(exam));
    Ok(Some(Value::Object(row)))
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

/// Both the published exam and a marked class use the same correction form.
fn correction_fields(
    source: &ExamSchedule,
    correction: ExamCorrection,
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
        _ => {
            return Err(RuleError::InvalidInput(
                "Enter both a start and an end time.".into(),
            ))
        }
    }
    if let Some(room) = filled(correction.room).filter(|room| *room != source.room) {
        row.insert("room".into(), room.into());
    }
    Ok(row)
}

fn filled(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// The stored override after the user marks one calendar session. A mark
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
    if let Some((source, _)) = published_source(workspace, school, key)? {
        let mut row = override_base(workspace, school, &source)?;
        row.remove("mark");
        if mark == "cancelled" || mark != source.kind || source.status == "cancelled" {
            row.insert("mark".into(), mark.into());
        }
        return finish_override(row);
    }
    if key.trim().is_empty() {
        return Err(RuleError::InvalidInput("Choose a session to mark.".into()));
    }
    let stored = effective_change(workspace, school, key)?;
    let mut row = session_override_base(stored.as_ref(), key);
    if mark == "class" && !source_cancels_session(workspace, school, key)? {
        return Ok(unmarked(row));
    }
    row.insert("mark".into(), mark.into());
    if matches!(mark, "exam" | "quiz") {
        // Always present on an exam mark, even empty, so a marked session is
        // never read as one from before exams kept their own fields.
        let exam = stored
            .and_then(|stored| stored.row.get("exam"))
            .filter(|exam| exam.is_object())
            .cloned()
            .unwrap_or_else(|| json!({}));
        row.insert("exam".into(), exam);
    }
    Ok(Some(Value::Object(row)))
}

/// Whether the published sources alone (calendar closures, 休講, the 演習
/// rotation) cancel this session, judged without the user's own record.
fn source_cancels_session(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
) -> Result<bool, RuleError> {
    Ok(session_with(workspace, &school.rooms, key, None)?
        .is_some_and(|session| session.cancelled == Some(true)))
}

/// The stored override after the person gives one class session a room. The
/// room it has anyway, or none, is dropped so later changes still reach it.
pub fn session_room_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    room: &str,
) -> Result<Option<Value>, RuleError> {
    let usual = session_with(workspace, &school.rooms, key, None)?.ok_or_else(no_class)?;
    let stored = effective_change(workspace, school, key)?;
    let mut row = session_override_base(stored.as_ref(), key);
    let mark = stored.and_then(|stored| stored.change.mark);
    row.remove("room");
    if crate::schedule::class_room::differs(school.rooms.table(), room, &usual.room) {
        row.insert("room".into(), room.into());
        row.insert("courseId".into(), usual.course_id.into());
    }
    match mark.as_deref() {
        Some("class") => {
            row.insert("mark".into(), "class".into());
            Ok(Some(Value::Object(row)))
        }
        // An exam or a quiz has a room of its own (`corrected_exam_override`).
        Some(_) => Err(no_class()),
        None => Ok(unmarked(row)),
    }
}

/// The stored correction after the user deletes this exam from their
/// schedule. A marked class session loses its mark and stays a class; a row
/// of the exam timetable is unlinked from the course, which every schedule
/// surface reads as "not mine" while search still finds it. Marking the
/// session or linking the course again restores it.
pub fn removed_exam_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
) -> Result<Option<Value>, RuleError> {
    if let Some((source, _)) = published_source(workspace, school, key)? {
        return linked_source_override(workspace, school, &source, None);
    }
    let stored = effective_change(workspace, school, key)?
        .filter(|stored| stored.change.mark.is_some())
        .ok_or(RuleError::ExamUnavailable)?;
    Ok(unmarked(session_override_base(Some(&stored), key)))
}
