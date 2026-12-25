//! The one-time conversion of the old session format (slotledger `7crxyp`):
//! the class-session rows of `schedule_overrides` and the added dates of
//! `course_overrides.extraClasses` become `session_records` that sync. A
//! converted record keeps the person's write times, so converting is no
//! edit. It runs after the store opens and after a copy is merged or
//! restored, so rows an older copy brings are converted too; a change it
//! cannot place stays as it was and is tried again next time.
use super::*;
use app_rules::schedule::occurrence::{
    convert_legacy_sessions, LegacyRows, StoredHistory, StoredRow, CONVERTED,
};
use app_rules::schedule::session_diff::Stamp;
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
            let stored = LegacyRows {
                schedule_overrides: stored_rows(write, "schedule_overrides")?,
                course_overrides: stored_rows(write, "course_overrides")?,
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
                retire(write, &stored, id)?;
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

/// The rows of an old-format table, deleted ones included, with what each
/// says of its writes as a merge reads it.
fn stored_rows(write: &WorkspaceWrite<'_, '_>, table: &str) -> Result<Vec<StoredRow>, DataError> {
    let stamp = |(ms, rev, device)| Stamp(ms, rev, device);
    Ok(write
        .rows(table)?
        .into_iter()
        .map(|row| {
            let written = app_rules::merge::edit_history::written(table, &row);
            let history = StoredHistory {
                fields: written
                    .fields
                    .into_iter()
                    .map(|(unit, at)| (unit, stamp(at)))
                    .collect(),
                deleted: written.deleted.map(stamp),
            };
            (row, history)
        })
        .collect())
}

/// Deletes an old session row the conversion holds now, marked as converted
/// (`CONVERTED`): a removal the person made stays told apart from it.
fn retire(write: &WorkspaceWrite<'_, '_>, stored: &LegacyRows, id: &str) -> Result<(), DataError> {
    let Some((row, _)) = stored
        .schedule_overrides
        .iter()
        .find(|(row, _)| row["id"].as_str() == Some(id))
    else {
        return Ok(());
    };
    let mut marked = row.clone();
    marked[CONVERTED] = true.into();
    let marked = write.put("schedule_overrides", marked, row["rev"].as_u64())?;
    write.delete("schedule_overrides", id, marked["rev"].as_u64())?;
    Ok(())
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
