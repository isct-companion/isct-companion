//! The one-time conversion of the old session format (slotledger `7crxyp`):
//! the class-session rows of `schedule_overrides` and the added dates of
//! `course_overrides.extraClasses` become `session_records` that sync. A
//! converted record keeps the person's write times, so converting is no edit. It runs after the store opens and after a copy
//! is merged or restored, so rows an older copy brings are converted too; a
//! change it cannot place stays as it was and is tried again next time.
use super::*;
use app_rules::schedule::occurrence::{convert_legacy_sessions, LegacyRows};
use app_rules::workspace::changes::WorkspaceChange;

impl DataStore {
    /// Converts what the workspace still holds in the old session format.
    /// Nothing is written when nothing is left to convert.
    pub fn convert_legacy_sessions(&self, source: WorkspaceChangeSource) -> Result<(), DataError> {
        let reads = [
            WorkspaceChange::Calendar,
            WorkspaceChange::Courses,
            WorkspaceChange::Exams,
        ];
        self.workspace_write(source, &reads, |write, current, school| {
            let stored_rows = |table: &str| -> Result<Vec<_>, DataError> {
                Ok(write
                    .rows(table)?
                    .into_iter()
                    .map(|row| {
                        let written = app_rules::merge::edit_history::written(table, &row);
                        (row, written)
                    })
                    .collect())
            };
            let stored = LegacyRows {
                schedule_overrides: stored_rows("schedule_overrides")?,
                course_overrides: stored_rows("course_overrides")?,
            };
            let conversion = convert_legacy_sessions(current, school, &stored)?;
            if conversion.is_empty() {
                return Ok(());
            }
            // Each record comes as the conversion makes it, its id and its
            // write times included: the same record whichever device or copy
            // converts it, merged into one this store already holds.
            for record in conversion.records {
                write.adopt("session_records", record)?;
            }
            for id in &conversion.retired {
                write.delete("schedule_overrides", id, None)?;
            }
            for (course_id, dates) in &conversion.converted_dates {
                leave_extra_classes(write, current, course_id, dates)?;
            }
            log::info!(
                target: "app_local::store",
                "Converted {} session changes and the added dates of {} courses",
                conversion.retired.len(),
                conversion.converted_dates.len()
            );
            Ok(())
        })
        .map(|_| ())
    }
}

/// Takes the converted dates out of the course's `extraClasses`, in the
/// course's one overlay row.
fn leave_extra_classes(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    course_id: &str,
    dates: &std::collections::BTreeSet<String>,
) -> Result<(), DataError> {
    let Some(course) = current["courses"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|course| course["id"].as_str() == Some(course_id))
    else {
        return Ok(());
    };
    let mut overlay = course
        .get("overrides")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let Some(Value::Array(listed)) = overlay.get("extraClasses") else {
        return Ok(());
    };
    let left: Vec<Value> = listed
        .iter()
        .filter(|date| date.as_str().is_none_or(|date| !dates.contains(date)))
        .cloned()
        .collect();
    if left.len() == listed.len() {
        return Ok(());
    }
    overlay.insert("extraClasses".into(), Value::Array(left));
    let source_key = course
        .get("sourceKey")
        .and_then(Value::as_str)
        .unwrap_or(course_id)
        .to_owned();
    overlay.insert("sourceKey".into(), source_key.into());
    overlay.insert("courseId".into(), course_id.into());
    let target = write.overlay_id("course_overrides", course)?;
    overlay.insert("id".into(), target.into());
    write.put("course_overrides", Value::Object(overlay), None)?;
    Ok(())
}
