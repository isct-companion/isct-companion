//! Where every change to an exam starts and ends: the exam as published, the
//! row that keeps what the person already stored, and whether anything
//! personal is left to store. Nothing here writes the row.
use super::adoption::{effective_change, existing_override, StoredChange};
use super::correction::{base_record, base_schedule, removed_view};
use super::published::{published_row, source_view_with, TermCourses};
use super::view::ExamView;
use crate::error::RuleError;
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::contracts::ScheduleChange;
use crate::workspace::periods::teaching_periods;
use serde_json::{json, Map, Value};

pub(super) const EXAM_SCHEDULE_FIELDS: [&str; 5] =
    ["date", "startTime", "endTime", "periods", "room"];

/// The exam as published, before the user's corrections: a row of the
/// timetable, or the last published facts of a corrected exam that left it.
/// None when `key` names no exam, such as a class session.
pub(super) fn published_source(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
) -> Result<Option<(ExamView, TermCourses)>, RuleError> {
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
    let change = existing_override(workspace, key)?.filter(ScheduleChange::names_exam);
    Ok(change.and_then(|change| {
        let term = &change.base.as_ref()?.term;
        let courses = TermCourses::new(workspace, term);
        let view = removed_view(&change, &school.rooms, term, &courses)?;
        Some((view, courses))
    }))
}

/// Identity and the existing personal fields. The recorded
/// published schedule stays until the user edits the schedule itself, so a
/// conflict outlives marking or linking the exam.
pub(super) fn override_base(
    workspace: &Value,
    school: &SchoolReads,
    source: &ExamView,
) -> Result<Map<String, Value>, RuleError> {
    let stored = effective_change(workspace, school, &source.key)?;
    let existing = stored.as_ref().map(|stored| stored.row);
    let mut row = Map::new();
    row.insert("targetKey".into(), source.key.clone().into());
    row.insert("targetKind".into(), "exam".into());
    for field in ["courseId", "title", "mark"] {
        if let Some(value) = existing
            .and_then(|row| row.get(field))
            .filter(|v| !v.is_null())
        {
            row.insert(field.into(), value.clone());
        }
    }
    for field in EXAM_SCHEDULE_FIELDS {
        if let Some(value) = existing.and_then(|row| row.get(field)) {
            row.insert(field.into(), value.clone());
        }
    }
    let base = stored
        .as_ref()
        .and_then(|stored| stored.change.base.as_ref());
    let schedule = base.map_or_else(|| source.source.clone(), base_schedule);
    row.insert("base".into(), base_record(source, &schedule));
    row.insert("hidden".into(), false.into());
    Ok(row)
}

pub(super) fn finish_override(row: Map<String, Value>) -> Result<Option<Value>, RuleError> {
    let personal = row.contains_key("courseId")
        || row.contains_key("mark")
        || EXAM_SCHEDULE_FIELDS
            .into_iter()
            .chain(["title"])
            .any(|field| row.contains_key(field));
    if !personal {
        return Ok(None);
    }
    // The record write applies `ScheduleChange::validate`.
    Ok(Some(Value::Object(row)))
}

/// A class session's override without its mark: identity and the
/// corrections the user made to it.
pub(super) fn session_override_base(
    stored: Option<&StoredChange>,
    key: &str,
) -> Map<String, Value> {
    let mut row = Map::new();
    if let Some(existing) = stored.and_then(|stored| stored.row.as_object()) {
        // Before exams kept their own fields, the exam form wrote its date,
        // time and room onto the session itself. On a marked session with no
        // `exam` yet those fields are the exam's: they are left behind here,
        // and the exam form writes them anew.
        let legacy_exam = matches!(
            existing.get("mark").and_then(Value::as_str),
            Some("exam" | "quiz")
        ) && !existing.contains_key("exam");
        for field in [
            "courseId",
            "date",
            "periods",
            "startTime",
            "endTime",
            "room",
            "title",
            "hidden",
        ] {
            if legacy_exam && EXAM_SCHEDULE_FIELDS.contains(&field) {
                continue;
            }
            if let Some(value) = existing.get(field).filter(|value| !value.is_null()) {
                row.insert(field.into(), value.clone());
            }
        }
    }
    row.insert("targetKey".into(), key.into());
    row.insert("targetKind".into(), "course".into());
    row.entry("hidden").or_insert(json!(false));
    row
}

/// A class session's override without a mark, kept only while it still
/// moves or hides the session.
pub(super) fn unmarked(row: Map<String, Value>) -> Option<Value> {
    let moved = ["date", "periods", "startTime", "endTime", "room", "title"]
        .iter()
        .any(|field| row.contains_key(*field));
    (moved || row.get("hidden").and_then(Value::as_bool) == Some(true))
        .then_some(Value::Object(row))
}
