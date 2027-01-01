//! The one-time conversion of the old session format (slotledger `7crxyp`):
//! the class-session rows of `schedule_overrides` and the added dates of
//! `course_overrides.extraClasses` become `session_records` that sync. A
//! converted record keeps the person's write times, so converting is no
//! edit. It runs after the store opens and after a copy is merged or
//! restored, so rows an older copy brings are converted too; a change it
//! cannot place stays as it was and is tried again next time.
use super::*;
use app_rules::merge::document::DELETED;
use app_rules::merge::old_copy::{edits, OldEdit};
use app_rules::schedule::occurrence::{convert_legacy_sessions, LegacyRows};
use app_rules::workspace::changes::WorkspaceChange;
use app_rules::workspace::contracts::{CourseOverride, ScheduleOverride};
use app_rules::workspace::fields::Stamp;

const RECORDS: &str = "session_records";

impl DataStore {
    /// Converts what the workspace still holds in the old session format.
    /// Nothing is written when nothing is left to convert.
    pub fn convert_legacy_sessions(&self, source: WorkspaceChangeSource) -> Result<(), DataError> {
        self.convert_sessions(source, false)
    }

    /// `restored` says that a restore just brought the old rows back.
    pub(super) fn convert_sessions(
        &self,
        source: WorkspaceChangeSource,
        restored: bool,
    ) -> Result<(), DataError> {
        // Most stores have no legacy inputs. A deleted row can still carry
        // a withdrawal, so only skip an entirely empty pair of tables.
        let pending: bool = self.open()?.query_row(
            "SELECT EXISTS(SELECT 1 FROM schedule_overrides)
                 OR EXISTS(SELECT 1 FROM course_overrides)",
            [],
            |row| row.get(0),
        )?;
        if !pending {
            return Ok(());
        }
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
            let stored = LegacyRows {
                schedule_overrides: write.written_rows::<ScheduleOverride>()?,
                course_overrides: write.written_rows::<CourseOverride>()?,
            };
            let conversion = convert_legacy_sessions(current, school, &stored)?;
            if conversion.is_empty() {
                return Ok(());
            }
            // Each record comes as the conversion makes it, its id and its
            // write times included: the same record whichever device or copy
            // converts it, merged into one this store already holds.
            let mut made = Vec::new();
            for row in conversion.records {
                let id = string_field(&row, "id")?;
                let mut synced = row.clone();
                course_keys::to_synced(write.transaction, RECORDS, &mut synced)?;
                made.push((row.clone(), edits(RECORDS, RECORDS, id, &synced)));
            }
            made.extend(
                conversion
                    .retired
                    .iter()
                    .filter_map(|id| retired(&stored, id)),
            );
            for (course_id, dates) in &conversion.converted_dates {
                made.extend(without_extra_classes(&stored, course_id, dates));
            }
            write.adopt(made, restored)?;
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

fn edit(table: &str, unit: String, value: Value, after: &Stamp) -> OldEdit {
    OldEdit {
        table: table.to_owned(),
        id: String::new(),
        unit,
        value,
        at: after.conversion_time(),
    }
}

/// Deletes an old session row the conversion holds now, at the time just
/// after its own last write (`conversion_time`): an edit of it made since on
/// another device, still on the old version, outranks the removal and is
/// converted when it arrives; and a removal the person made stays told apart.
fn retired(stored: &LegacyRows, id: &str) -> Option<(Value, Vec<OldEdit>)> {
    let mut rows = stored.schedule_overrides.iter();
    let (row, written) = rows.find(|(row, _)| row["id"] == id)?;
    let after = written.fields.values().max().cloned().unwrap_or_default();
    let deleted = row["updatedAt"].clone();
    let edit = edit("schedule_overrides", DELETED.into(), deleted, &after);
    Some((row.clone(), vec![edit]))
}

/// Takes the converted dates out of the course's `extraClasses`, each at the
/// time just after it was added: an edit of the list made since elsewhere
/// outranks it, and taking a date out stays the person's own to tell apart
/// (`conversion_time`).
fn without_extra_classes<'a>(
    stored: &'a LegacyRows,
    course_id: &'a str,
    dates: &'a BTreeSet<String>,
) -> impl Iterator<Item = (Value, Vec<OldEdit>)> + 'a {
    let rows = stored.course_overrides.iter();
    let rows = rows.filter(move |(row, _)| row["courseId"] == course_id);
    rows.map(move |(row, written)| {
        let edits = dates.iter().filter_map(|date| {
            let unit = format!("extraClasses/{date}");
            let after = written.fields.get(&unit)?;
            Some(edit("course_overrides", unit, Value::Null, after))
        });
        (row.clone(), edits.collect())
    })
}
