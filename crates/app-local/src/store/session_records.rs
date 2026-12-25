//! The one-time conversion of the old session format (slotledger `7crxyp`):
//! the class-session rows of `schedule_overrides` and the added dates of
//! `course_overrides.extraClasses` become `session_records` that sync. A
//! converted record keeps the person's write times, so converting is no
//! edit. It runs after the store opens and after a copy is merged or
//! restored, so rows an older copy brings are converted too; a change it
//! cannot place stays as it was and is tried again next time.
use super::*;
use app_rules::schedule::occurrence::{
    conversion_time, convert_legacy_sessions, stamps, LegacyRows, StoredHistory, StoredRow,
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
                meetings: stored_rows(write, "manual_courses")?
                    .into_iter()
                    .filter_map(|(row, history)| {
                        let id = row["id"].as_str()?.to_owned();
                        Some((id, history.fields.get("meetings")?.clone()))
                    })
                    .collect(),
                session_records: stored_rows(write, "session_records")?,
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
                leave_extra_classes(write, &stored, current, course_id, dates)?;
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

/// Deletes an old session row the conversion holds now, at the time just
/// after its own last write (`conversion_time`): an edit of it made since on
/// another device, still on the old version, outranks the removal and is
/// converted when it arrives; and a removal the person made stays told apart.
fn retire(write: &WorkspaceWrite<'_, '_>, stored: &LegacyRows, id: &str) -> Result<(), DataError> {
    let Some((row, history)) = stored
        .schedule_overrides
        .iter()
        .find(|(row, _)| row["id"].as_str() == Some(id))
    else {
        return Ok(());
    };
    let after = history.fields.values().max().cloned().unwrap_or_default();
    let at = conversion_time(&after);
    let rev = row["rev"].as_u64().unwrap_or_default() + 1;
    let mut retired = row.clone();
    retired["rev"] = rev.into();
    retired["deletedAt"] = row["updatedAt"].clone();
    retired["history"] = json!({
        "rev": rev,
        "fields": stamps(&history.fields),
        "deletion": {"at": [at.0, at.1, at.2], "deleted": row["updatedAt"]},
    });
    write.adopt("schedule_overrides", retired)
}

/// Takes the converted dates out of the course's `extraClasses`, in the
/// course's one overlay row.
fn leave_extra_classes(
    write: &WorkspaceWrite<'_, '_>,
    stored: &LegacyRows,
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
    // Each date leaves at the time just after it was added: an edit of the
    // list made since elsewhere outranks it, and taking a date out stays the
    // person's own to tell apart (`conversion_time`).
    if let Some((row, history)) = stored
        .course_overrides
        .iter()
        .find(|(row, _)| row["id"].as_str() == Some(target.as_str()))
    {
        let mut fields = history.fields.clone();
        for date in dates {
            let unit = format!("extraClasses/{date}");
            let after = fields.get(&unit).cloned().unwrap_or_default();
            fields.insert(unit, conversion_time(&after));
        }
        let rev = row["rev"].as_u64().unwrap_or_default() + 1;
        let mut kept = row.clone();
        kept["extraClasses"] = overlay["extraClasses"].clone();
        kept["rev"] = rev.into();
        kept["history"] = json!({"rev": rev, "fields": stamps(&fields)});
        return write.adopt("course_overrides", kept);
    }
    overlay.insert("id".into(), target.into());
    write.put("course_overrides", Value::Object(overlay), None)?;
    Ok(())
}
