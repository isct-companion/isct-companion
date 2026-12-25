//! The one-time conversion of the old session format (slotledger `7crxyp`):
//! the class-session rows of `schedule_overrides` and the added dates of
//! `course_overrides.extraClasses` become `session_records` that sync. A
//! converted record keeps the person's write times, so converting is no
//! edit. It runs after the store opens and after a copy is merged or
//! restored, so rows an older copy brings are converted too; a change it
//! cannot place stays as it was and is tried again next time.
use super::*;
use app_rules::merge::edit_history::with_history;
use app_rules::schedule::occurrence::{convert_legacy_sessions, LegacyRows};
use app_rules::workspace::changes::WorkspaceChange;

impl DataStore {
    /// Converts what the workspace still holds in the old session format.
    /// Nothing is written when nothing is left to convert.
    pub fn convert_legacy_sessions(&self, source: WorkspaceChangeSource) -> Result<(), DataError> {
        // Everything the agenda reads to place a course's lessons: its
        // placements in plans and registrations, and the terms' dates in
        // the settings, besides the calendar, courses and exams.
        let reads = [
            WorkspaceChange::Calendar,
            WorkspaceChange::Courses,
            WorkspaceChange::Exams,
            WorkspaceChange::Plans,
            WorkspaceChange::Registrations,
            WorkspaceChange::Settings,
        ];
        self.workspace_write(source, &reads, |write, current, school| {
            let rows = |table| write.rows(table).map(|rows| with_history(table, rows));
            let stored = LegacyRows {
                schedule_overrides: rows("schedule_overrides")?,
                course_overrides: rows("course_overrides")?,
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
    let at = after.conversion_time();
    let rev = row["rev"].as_u64().unwrap_or_default() + 1;
    let mut retired = row.clone();
    retired["rev"] = rev.into();
    retired["deletedAt"] = row["updatedAt"].clone();
    retired["history"] = json!({
        "rev": rev,
        "fields": history.fields,
        "deletion": {"at": at, "deleted": row["updatedAt"]},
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
    let Some(course) = app_rules::workspace::records::array(current, "courses")
        .iter()
        .find(|course| course["id"].as_str() == Some(course_id))
    else {
        return Ok(());
    };
    let Some(mut listed) = course["overrides"]["extraClasses"].as_array().cloned() else {
        return Ok(());
    };
    let count = listed.len();
    listed.retain(|date| date.as_str().is_none_or(|date| !dates.contains(date)));
    if listed.len() == count {
        return Ok(());
    }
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
            let at = fields.entry(format!("extraClasses/{date}")).or_default();
            *at = at.conversion_time();
        }
        let rev = row["rev"].as_u64().unwrap_or_default() + 1;
        let mut kept = row.clone();
        kept["extraClasses"] = listed.into();
        kept["rev"] = rev.into();
        kept["history"] = json!({"rev": rev, "fields": fields});
        return write.adopt("course_overrides", kept);
    }
    let mut overlay = course["overrides"].clone();
    overlay["extraClasses"] = listed.into();
    overlay["id"] = target.into();
    overlay["sourceKey"] = course["sourceKey"].as_str().unwrap_or(course_id).into();
    overlay["courseId"] = course_id.into();
    write.put("course_overrides", overlay, None)?;
    Ok(())
}
