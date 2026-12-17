//! Deadlines the person adds themselves. Each is an assignment mark that
//! carries its own assignment (`contracts::CustomDeadline`), so it syncs and
//! backs up with the person's other marks and needs no table of its own; the
//! workspace reads it as an assignment with `custom: true`.
use super::*;
use crate::schedule::{is_custom_assignment, is_other_deadline};

/// The fields of a deadline the person adds or edits.
pub(super) struct CustomDeadlineDraft {
    pub title: String,
    pub due_at: String,
    pub course_id: Option<String>,
    /// A school-catalog course instead of one of the person's.
    pub course_code: Option<String>,
    pub course_title: Option<String>,
    pub url: Option<String>,
}

fn trimmed(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// A web page's address as typed: `lms.s.isct.ac.jp/…` or `www.…` without a
/// scheme opens over https, as a browser's address bar would. Only http and
/// https pages with a dotted host are kept. A `://` further in, as in
/// `example.com/?next=https://…`, is part of the address, not its scheme.
fn web_address(typed: &str) -> Result<String, DataError> {
    let invalid =
        || DataError::InvalidInput("Enter a web address, such as lms.s.isct.ac.jp.".into());
    let has_scheme = typed
        .split_once("://")
        .is_some_and(|(before, _)| !before.contains(['/', '?', '#']));
    let full = if has_scheme {
        typed.to_owned()
    } else {
        format!("https://{typed}")
    };
    let parsed = url::Url::parse(&full).map_err(|_| invalid())?;
    let dotted = parsed.host_str().is_some_and(|host| host.contains('.'));
    // `mailto:a@example.com` and `a@example.com` would read as a user name.
    let mail = !has_scheme && !parsed.username().is_empty();
    if !matches!(parsed.scheme(), "http" | "https") || !dotted || mail {
        return Err(invalid());
    }
    Ok(parsed.into())
}

/// Adds a deadline, or edits `existing_id`, keeping its hidden, pinned and
/// completed marks.
pub(super) fn save_custom_deadline(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    draft: CustomDeadlineDraft,
    existing_id: Option<String>,
) -> Result<(), DataError> {
    let title = draft.title.trim();
    if title.is_empty() {
        return Err(DataError::InvalidInput("Give the deadline a name.".into()));
    }
    let due = chrono::DateTime::parse_from_rfc3339(draft.due_at.trim())
        .map_err(|_| DataError::InvalidInput("Choose a valid deadline.".into()))?;
    let course_id = trimmed(draft.course_id);
    if let Some(id) = &course_id {
        visible_row(current, "courses", id).ok_or_else(|| "course was not found".to_string())?;
    }
    // A catalog course is kept by its code; the person's own course wins.
    let course_code = trimmed(draft.course_code).filter(|_| course_id.is_none());
    let course_title = course_code
        .as_ref()
        .map(|code| trimmed(draft.course_title).unwrap_or_else(|| code.clone()));
    let url = trimmed(draft.url)
        .map(|url| web_address(&url))
        .transpose()?;
    let existing = existing_id
        .as_deref()
        .map(|id| custom_row(current, id))
        .transpose()?;
    let key = existing_id.unwrap_or_else(|| format!("custom:{}", Uuid::now_v7()));
    let custom = json!({
        "title": title,
        "dueAt": due.to_rfc3339(),
        "courseId": course_id,
        "courseCode": course_code,
        "courseTitle": course_title,
        "url": url,
    });
    put_mark(write, &key, existing, custom, |_| {})
}

/// Completes a deadline the person added, or reopens it. One of no course of
/// theirs (その他) keeps no record: completing it deletes it.
pub(super) fn set_custom_deadline_done(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    assignment_id: &str,
    done: bool,
) -> Result<(), DataError> {
    let row = custom_row(current, assignment_id)?;
    if done && is_other_deadline(current, row) {
        return delete_custom_deadline(write, current, assignment_id);
    }
    put_mark(
        write,
        assignment_id,
        Some(row),
        custom_payload(row),
        |mark| {
            mark["completedAt"] = if done {
                Value::String(
                    crate::clock::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                )
            } else {
                Value::Null
            };
        },
    )
}

/// Deletes a deadline the person added: every device's mark for it.
pub(super) fn delete_custom_deadline(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    assignment_id: &str,
) -> Result<(), DataError> {
    custom_row(current, assignment_id)?;
    for mark in write.rows("assignment_marks")? {
        if mark.get("deletedAt").is_none_or(Value::is_null)
            && mark.get("sourceKey").and_then(Value::as_str) == Some(assignment_id)
        {
            let id = string(&mark, "id")?;
            write.delete("assignment_marks", id, revision(&mark))?;
        }
    }
    Ok(())
}

/// The `custom` part of a mark, rebuilt from the assignment the workspace
/// reads, so a mark written for it (hide, pin, complete) keeps it. One that
/// names a catalog course keeps the code, not the course it reads as.
pub(crate) fn custom_payload(row: &Value) -> Value {
    let code = row
        .get("courseCode")
        .and_then(Value::as_str)
        .filter(|code| !code.is_empty());
    json!({
        "title": row.get("title"),
        "dueAt": row.get("dueAt"),
        "courseId": row
            .get("courseId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty() && code.is_none()),
        "courseCode": code,
        "courseTitle": code.and(row.get("courseTitle")),
        "url": row.get("sourceUrl"),
    })
}

fn custom_row<'a>(current: &'a Value, id: &str) -> Result<&'a Value, DataError> {
    visible_row(current, "assignments", id)
        .filter(|row| is_custom_assignment(row))
        .ok_or_else(|| "deadline was not found".to_string().into())
}

fn put_mark(
    write: &WorkspaceWrite<'_, '_>,
    key: &str,
    existing: Option<&Value>,
    custom: Value,
    change: impl FnOnce(&mut Value),
) -> Result<(), DataError> {
    let flag = |name: &str| {
        existing
            .and_then(|row| row.get(name))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    // The deadline's one overlay row, which every later write reuses.
    let id = match existing {
        Some(row) => write.overlay_id("assignment_marks", row)?,
        None => write.overlay_id("assignment_marks", &json!({"id": key}))?,
    };
    let mut mark = json!({
        "id": id,
        "sourceKey": key,
        "assignmentId": key,
        "hidden": flag("hidden"),
        "pinned": flag("pinned"),
        "completedAt": existing.and_then(|row| row.get("completedAt")),
        "custom": custom,
    });
    change(&mut mark);
    write.put("assignment_marks", mark, None).map(|_| ())
}
