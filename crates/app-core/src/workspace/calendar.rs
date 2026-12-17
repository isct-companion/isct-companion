use super::*;

/// Saves a form's row and returns its id: a new row without `editing`, else
/// the edited row, checked at the revision the form was opened on.
pub(super) fn save_simple_record<F>(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    field: &str,
    table: &str,
    draft: Value,
    editing: Option<EditedRow>,
    enrich: F,
) -> Result<String, DataError>
where
    F: FnOnce(&mut Map<String, Value>) -> Result<(), DataError>,
{
    let mut row = draft;
    let object = object_mut(&mut row, "record draft")?;
    let id = match editing {
        Some(editing) => {
            edited_row(current, field, &editing)?;
            editing.id
        }
        None => Uuid::now_v7().to_string(),
    };
    object.insert("id".into(), Value::String(id.clone()));
    enrich(object)?;
    write.put(table, row, None)?;
    Ok(id)
}

pub(super) fn save_calendar_exception(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    draft: Value,
    editing: Option<EditedRow>,
) -> Result<(), DataError> {
    let date = string(&draft, "date")?.to_string();
    chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d")
        .map_err(|_| DataError::from("calendar exception date is invalid"))?;
    let label = string(&draft, "label")?.trim().to_string();
    if label.is_empty() {
        return Err("calendar exception label is required".into());
    }
    let kind = string(&draft, "type")?.to_string();
    if !matches!(
        kind.as_str(),
        "no-class" | "holiday" | "break" | "replacement"
    ) {
        return Err("calendar exception type is invalid".into());
    }
    if kind == "replacement"
        && !draft
            .get("replacementDay")
            .and_then(Value::as_u64)
            .is_some_and(|day| (1..=7).contains(&day))
    {
        return Err("replacement day must be within 1..7".into());
    }
    if rows(current, "exceptions")?.any(|row| {
        row.get("date").and_then(Value::as_str) == Some(date.as_str())
            && row.get("deletedAt").is_none_or(Value::is_null)
            && row.get("id").and_then(Value::as_str) != editing.as_ref().map(|row| row.id.as_str())
    }) {
        return Err("that date already has a calendar exception".into());
    }
    let mut draft = draft;
    let object = object_mut(&mut draft, "calendar exception")?;
    object.insert("label".into(), Value::String(label));
    if kind != "replacement" {
        object.remove("replacementDay");
    }
    save_simple_record(
        write,
        current,
        "exceptions",
        "calendar_exceptions",
        draft,
        editing,
        |_| Ok(()),
    )
    .map(|_| ())
}

/// Turns a scheduled task on or off; its definition and run record stay as
/// stored.
pub(super) fn set_scheduled_task_enabled(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    task_id: &str,
    enabled: bool,
) -> Result<(), DataError> {
    let task = visible_row(current, "scheduledTasks", task_id)
        .ok_or_else(|| DataError::conflict("scheduled task no longer exists"))?;
    let mut updated = task.clone();
    object_mut(&mut updated, "scheduled task")?.insert("enabled".into(), Value::Bool(enabled));
    write
        .put("scheduled_tasks", updated, revision(task))
        .map(|_| ())
}

pub(super) fn record_scheduled_task_run(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    task_id: &str,
    occurrence_at: String,
    run_at: String,
    result: String,
) -> Result<(), DataError> {
    chrono::DateTime::parse_from_rfc3339(&occurrence_at)
        .map_err(|_| DataError::from("task occurrence must be RFC 3339"))?;
    chrono::DateTime::parse_from_rfc3339(&run_at)
        .map_err(|_| DataError::from("task run time must be RFC 3339"))?;
    let task = visible_row(current, "scheduledTasks", task_id)
        .ok_or_else(|| "scheduled task no longer exists".to_string())?;
    let mut updated = task.clone();
    let object = object_mut(&mut updated, "scheduled task")?;
    object.insert("lastOccurrenceAt".into(), Value::String(occurrence_at));
    object.insert("lastRunAt".into(), Value::String(run_at));
    object.insert("lastResult".into(), Value::String(result));
    write
        .put("scheduled_tasks", updated, revision(task))
        .map(|_| ())
}

pub(super) fn set_subscription(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    subscription_kind: String,
    enabled: Option<bool>,
    url: Option<String>,
) -> Result<(), DataError> {
    if !matches!(
        subscription_kind.as_str(),
        "calendar" | "departments" | "important-dates" | "exams"
    ) {
        return Err("subscription kind is invalid".into());
    }
    if url.as_ref().is_some_and(|url| !url.starts_with("https://")) {
        return Err("subscription URL must use HTTPS".into());
    }
    let existing = rows(current, "subscriptions")?.find(|row| {
        row.get("kind").and_then(Value::as_str) == Some(&subscription_kind)
            && row.get("deletedAt").is_none_or(Value::is_null)
    });
    let mut row = existing.cloned().unwrap_or_else(|| {
        json!({
            "id":format!("subscription:public:{subscription_kind}"),
            "kind":subscription_kind,
            "url":crate::reference_refresh::PUBLIC_INDEX,
            "enabled":true
        })
    });
    let object = object_mut(&mut row, "subscription")?;
    if let Some(enabled) = enabled {
        object.insert("enabled".into(), Value::Bool(enabled));
    }
    if let Some(url) = url {
        object.insert("url".into(), Value::String(url));
    }
    write
        .put("subscriptions", row, existing.and_then(revision))
        .map(|_| ())
}

pub(super) fn delete_visible(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    field: &str,
    table: &str,
    id: &str,
) -> Result<(), DataError> {
    let row =
        visible_row(current, field, id).ok_or_else(|| format!("{field} record was not found"))?;
    write.delete(table, id, revision(row)).map(|_| ())
}

pub(super) fn save_intensive(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
    draft: Value,
    editing: Option<EditedRow>,
) -> Result<(), DataError> {
    if visible_row(current, "courses", course_id).is_none() {
        return Err("course was not found".into());
    }
    // One schedule per course: a form opened on none must not add a second.
    if editing.is_none()
        && rows(current, "intensiveSchedules")?.any(|row| {
            row["courseId"] == course_id && row.get("deletedAt").is_none_or(Value::is_null)
        })
    {
        return Err(DataError::conflict(
            "this course's intensive dates were set elsewhere",
        ));
    }
    save_simple_record(
        write,
        current,
        "intensiveSchedules",
        "intensive_schedules",
        draft,
        editing,
        |row| {
            row.insert("courseId".into(), Value::String(course_id.into()));
            Ok(())
        },
    )
    .map(|_| ())
}

/// Hides, pins or completes one assignment; agent tools share this rule.
pub(crate) fn set_assignment_mark(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    assignment_id: &str,
    hidden: Option<bool>,
    pinned: Option<bool>,
    completed_at: Option<String>,
) -> Result<(), DataError> {
    let assignment = visible_row(current, "assignments", assignment_id)
        .ok_or_else(|| "assignment was not found".to_string())?;
    let source_key = assignment
        .get("sourceKey")
        .and_then(Value::as_str)
        .unwrap_or(assignment_id);
    let mark_id = write.overlay_id("assignment_marks", assignment)?;
    let mut mark = json!({
        "id":mark_id,
        "sourceKey":source_key,
        "assignmentId":assignment_id,
        "hidden":hidden.unwrap_or_else(|| assignment.get("hidden").and_then(Value::as_bool).unwrap_or(false)),
        "pinned":pinned.unwrap_or_else(|| assignment.get("pinned").and_then(Value::as_bool).unwrap_or(false)),
        "completedAt":completed_at.or_else(|| assignment.get("completedAt").and_then(Value::as_str).map(str::to_string))
    });
    // A deadline the person added lives in its mark; keep it.
    if crate::schedule::is_custom_assignment(assignment) {
        mark["custom"] = custom_payload(assignment);
    }
    write.put("assignment_marks", mark, None).map(|_| ())
}

/// The most lesson marks a course keeps: two quarters of classes twice a
/// week, with room to spare; the oldest go first.
const LESSON_MARKS: usize = 60;

pub(super) fn record_lesson(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
    occurrence: String,
    section_id: u64,
) -> Result<(), DataError> {
    let mut marks = lesson_marks(current, course_id)?;
    marks.retain(|mark| !crate::schedule::same_lesson_class(&mark.occurrence, &occurrence));
    marks.push(LessonAnchor {
        occurrence,
        section_id,
    });
    set_lesson_marks(write, current, course_id, marks)
}

pub(super) fn remove_lesson_mark(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
    occurrence: &str,
) -> Result<(), DataError> {
    let mut marks = lesson_marks(current, course_id)?;
    marks.retain(|mark| !crate::schedule::same_lesson_class(&mark.occurrence, occurrence));
    set_lesson_marks(write, current, course_id, marks)
}

pub(super) fn set_lesson_marks(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
    mut marks: Vec<LessonAnchor>,
) -> Result<(), DataError> {
    if marks
        .iter()
        .any(|mark| chrono::DateTime::parse_from_rfc3339(&mark.occurrence).is_err())
    {
        return Err("lesson occurrence must be RFC 3339".into());
    }
    let course = visible_row(current, "courses", course_id)
        .ok_or_else(|| "course was not found".to_string())?;
    if marks.len() > LESSON_MARKS {
        marks.drain(..marks.len() - LESSON_MARKS);
    }
    let log = serde_json::to_value(marks).map_err(|error| DataError::from(error.to_string()))?;
    put_course_override(write, course, [("lessonLog", log)])
}

/// The most class dates a course keeps added: a quarter's worth twice over.
const EXTRA_CLASSES: usize = 60;

/// Saves the class-days editor's draft in one write (slotledger `3eb157`).
pub(super) fn edit_class_days(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    school: &crate::schedule::SchoolReads,
    course_id: &str,
    draft: &crate::schedule::ClassDayDraft,
) -> Result<(), DataError> {
    let schedule = |error: crate::schedule::ScheduleError| DataError::from(error.to_string());
    let course = visible_row(current, "courses", course_id)
        .ok_or_else(|| "course was not found".to_string())?;
    if !draft.add.is_empty() || !draft.remove.is_empty() {
        let span = crate::schedule::class_day_span(current, course_id).map_err(schedule)?;
        let classes =
            crate::schedule::course_classes(current, school, course_id).map_err(schedule)?;
        for date in &draft.add {
            if chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err() {
                return Err("class date must be YYYY-MM-DD".into());
            }
            if !span.as_ref().is_some_and(|(from, to)| {
                from.as_str() <= date.as_str() && date.as_str() <= to.as_str()
            }) {
                return Err(DataError::InvalidInput(
                    "the date is outside the course's quarters".into(),
                ));
            }
            // A day already on the list is switched, not added again.
            if classes.iter().any(|class| &class.date == date) && !draft.remove.contains(date) {
                return Err(DataError::InvalidInput(
                    "the course already has a class that day".into(),
                ));
            }
        }
        let dates = crate::schedule::drafted_extra_dates(course, draft);
        if dates.len() > EXTRA_CLASSES {
            return Err(DataError::InvalidInput("too many added class dates".into()));
        }
        put_course_override(write, course, [("extraClasses", json!(dates))])?;
    }
    if draft.marks.is_empty() {
        return Ok(());
    }
    // Each mark is judged on the class days as the added dates leave them,
    // so a draft can cancel a day it adds.
    let dates_only = crate::schedule::ClassDayDraft {
        add: draft.add.clone(),
        remove: draft.remove.clone(),
        ..Default::default()
    };
    let preview = crate::schedule::with_class_draft(current, school, course_id, &dates_only)
        .map_err(schedule)?;
    for mark in &draft.marks {
        let row = crate::schedule::marked_session_override(
            &preview,
            school,
            &mark.key,
            mark.mark.as_str(),
        )
        .map_err(schedule)?;
        super::save_exam_override(write, current, school, &mark.key, row)?;
    }
    Ok(())
}

fn lesson_marks(current: &Value, course_id: &str) -> Result<Vec<LessonAnchor>, DataError> {
    let course = visible_row(current, "courses", course_id)
        .ok_or_else(|| "course was not found".to_string())?;
    Ok(crate::schedule::stored_lesson_marks(course))
}
