//! The person's edits over the school's records: which of several rows for one
//! target stands, and what a course or an assignment shows with it.
use crate::error::RuleError;
use crate::workspace::course_ids::subject_of;
use crate::workspace::records::{string_field, updated_at};
use serde_json::{json, Value};

/// The winning personal row for a course or assignment, including a deletion.
pub(crate) fn effective_overlay<'a>(
    rows: &'a [Value],
    record: &Value,
    id_field: &str,
) -> Option<&'a Value> {
    let id = record.get("id").and_then(Value::as_str)?;
    let source_key = record
        .get("sourceKey")
        .and_then(Value::as_str)
        .unwrap_or(id);
    rows.iter()
        .filter(|row| {
            row.get("sourceKey").and_then(Value::as_str) == Some(source_key)
                || row.get(id_field).and_then(Value::as_str) == Some(id)
        })
        .max_by(|a, b| compare_rows(a, b))
}

/// A course can inherit the newest live colour from another offering of its
/// subject. Choose each offering's effective row before looking at its colour.
pub(crate) fn subject_color<'a>(
    rows: &'a [Value],
    course: &Value,
) -> Result<Option<&'a Value>, RuleError> {
    let id = string_field(course, "id")?;
    let Some(subject) = subject_of(id) else {
        return Ok(None);
    };
    let same_subject = |row: &&Value| {
        row["courseId"]
            .as_str()
            .is_some_and(|other| other != id && subject_of(other) == Some(subject))
    };
    let mut winners = std::collections::BTreeMap::<&str, &Value>::new();
    for row in rows.iter().filter(same_subject) {
        let other = string_field(row, "courseId")?;
        if winners
            .get(other)
            .is_none_or(|old| compare_rows(row, old).is_gt())
        {
            winners.insert(other, row);
        }
    }
    Ok(winners
        .into_values()
        .filter(|row| row["deletedAt"].is_null() && row["color"].is_string())
        .max_by(|a, b| compare_rows(a, b))
        .and_then(|row| row.get("color")))
}

/// Revisions belong to a single ID. Among independent IDs that already name
/// one target, keep the most recently edited live row, or the last deletion
/// when all are deleted. This also preserves what existing stores displayed.
fn compare_rows(a: &Value, b: &Value) -> std::cmp::Ordering {
    a["deletedAt"]
        .is_null()
        .cmp(&b["deletedAt"].is_null())
        .then_with(|| updated_at(a).ok().cmp(&updated_at(b).ok()))
        .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
}

pub fn mark_assignments(workspace: &mut Value, marks: &[Value]) {
    if let Some(assignments) = workspace
        .get_mut("assignments")
        .and_then(Value::as_array_mut)
    {
        for assignment in assignments {
            let Some(mark) = effective_overlay(marks, assignment, "assignmentId") else {
                continue;
            };
            if !mark["deletedAt"].is_null() {
                continue;
            }
            if let Some(object) = assignment.as_object_mut() {
                if mark.get("hidden").and_then(Value::as_bool) == Some(true) {
                    object.insert("hidden".into(), Value::Bool(true));
                }
                object.insert(
                    "pinned".into(),
                    json!(mark.get("pinned").and_then(Value::as_bool).unwrap_or(false)),
                );
                if let Some(completed) = mark.get("completedAt").and_then(Value::as_str) {
                    object.insert("completedAt".into(), Value::String(completed.to_string()));
                }
            }
        }
    }
}

/// Puts the person's edits of a course on it, with the colour another year's
/// offering of its subject has where it has none of its own.
pub fn edit_courses(workspace: &mut Value, overrides: &[Value]) -> Result<(), RuleError> {
    if let Some(courses) = workspace.get_mut("courses").and_then(Value::as_array_mut) {
        for course in courses {
            let overlay = effective_overlay(overrides, course, "courseId");
            if let Some(overlay) = overlay.filter(|row| row["deletedAt"].is_null()) {
                if let Some(object) = course.as_object_mut() {
                    object.insert(
                        "overrides".into(),
                        json!({
                            "title": overlay.get("title"),
                            "instructor": overlay.get("instructor"),
                            "color": overlay.get("color"),
                            "lessonLog": overlay.get("lessonLog"),
                            "extraClasses": overlay.get("extraClasses"),
                            "rooms": overlay.get("rooms")
                        }),
                    );
                }
            }
            if course
                .pointer("/overrides/color")
                .and_then(Value::as_str)
                .is_none()
            {
                if let Some(color) = subject_color(overrides, course)? {
                    if !course["overrides"].is_object() {
                        course["overrides"] = json!({});
                    }
                    course["overrides"]["color"] = color.clone();
                }
            }
            // The course editor writes a catalog or LMS course's
            // effective overlay, including its deletion or absence.
            if course.pointer("/source/provider").and_then(Value::as_str) != Some("manual") {
                course["editVersion"] =
                    overlay.map_or_else(|| json!("missing"), |row| row["editVersion"].clone());
                let rev = overlay.as_ref().and_then(|row| row["rev"].as_u64());
                course["rev"] = rev.unwrap_or(0).into();
            }
        }
    }
    Ok(())
}
