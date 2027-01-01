//! Which changes shells hear of when a commit touched a table, and whose data
//! the table holds: the store's own list of its tables.
use app_rules::workspace::changes::WorkspaceChange::{self, *};
use std::collections::BTreeSet;

/// Which group of tables a table belongs to. Only user-owned rows reach cloud
/// sync, so only their commits bring a capture forward.
#[derive(Clone, Copy, PartialEq)]
enum Owner {
    User,
    /// Stored with the user tables, but never sent to another device.
    Local,
    Cache,
    /// The sync engine's bookkeeping about cache rows.
    Sync,
}

/// Every table a commit can report, with the changes it feeds. A table not
/// listed here is reported as every change and as user-owned, so a new
/// table is over-refreshed rather than missed; the test that lists every
/// table of the store fails until it is added.
const TABLES: &[(&str, &[WorkspaceChange], Owner)] = &[
    ("lms_courses", &[Courses], Owner::Cache),
    ("manual_courses", &[Courses], Owner::User),
    ("manual_memberships", &[Courses], Owner::User),
    ("course_overrides", &[Courses], Owner::User),
    ("course_keys", &[Courses, Plans], Owner::Local),
    ("merged_courses", &[Courses], Owner::Cache),
    ("merged_memberships", &[Courses], Owner::Cache),
    ("merged_terms", &[Courses], Owner::Cache),
    ("merge_state", &[], Owner::Cache),
    ("lms_items", &[Materials], Owner::Cache),
    ("assignments", &[Assignments], Owner::Cache),
    ("assignment_marks", &[Assignments], Owner::User),
    ("registrations", &[Registrations], Owner::Cache),
    ("registration_states", &[Registrations], Owner::Cache),
    ("grades", &[Grades], Owner::Cache),
    ("gpa_by_term", &[Grades], Owner::Cache),
    ("gpa_summary", &[Grades], Owner::Cache),
    ("requirement_progress", &[Grades], Owner::Cache),
    ("offerings", &[Finder], Owner::Cache),
    ("offerings_fts", &[Finder], Owner::Cache),
    ("departments", &[Finder], Owner::Cache),
    ("recommended_courses", &[Finder], Owner::Cache),
    // The subject registry decides which study-guide rows mark an offering.
    ("subjects", &[Finder], Owner::Cache),
    ("subject_codes", &[Finder], Owner::Cache),
    // Bookkeeping of the catalog's files; the offerings carry the change.
    ("catalog_files", &[], Owner::Cache),
    ("room_changes", &[Courses], Owner::Cache),
    // Read models name courses', exams' and offerings' rooms with it.
    ("room_table", &[Courses, Exams, Finder], Owner::Cache),
    // Read by the page that asked for the file, which waits for it.
    ("syllabus_files", &[], Owner::Cache),
    ("academic_calendar", &[Calendar], Owner::Cache),
    ("important_dates", &[Calendar], Owner::Cache),
    ("class_schedules", &[Calendar], Owner::Cache),
    ("calendar_exceptions", &[Calendar], Owner::User),
    ("schedule_overrides", &[Calendar], Owner::User),
    ("session_records", &[Calendar], Owner::User),
    ("intensive_schedules", &[Calendar], Owner::User),
    ("exams", &[Exams], Owner::Cache),
    // The campus map's file; its key's freshness, committed with it, is the
    // change map shells hear.
    #[cfg(feature = "campus-map")]
    ("campus_map", &[], Owner::Cache),
    ("announcements", &[Announcements], Owner::Cache),
    ("plan_items", &[Plans], Owner::User),
    ("personal_events", &[Events], Owner::User),
    ("subscriptions", &[Subscriptions], Owner::User),
    ("scheduled_tasks", &[ScheduledTasks], Owner::Local),
    // Logical settings events refresh views. Only the physical synced table
    // and changes to the document can request a cloud capture.
    ("settings", &[Settings], Owner::Local),
    ("synced_settings", &[Settings], Owner::User),
    ("local_settings", &[Settings], Owner::Local),
    ("school_identity", &[Settings], Owner::Cache),
    // What the user tables are generated from; they carry the change.
    ("user_document", &[], Owner::User),
    ("user_changes", &[], Owner::User),
    ("user_direct_tables", &[], Owner::Local),
    ("user_hidden_revisions", &[], Owner::Local),
    ("unread_records", &[], Owner::Local),
    ("dataset_state", &[Freshness], Owner::Sync),
    // Run records are diagnostics; no view shows them.
    ("sync_runs", &[], Owner::Sync),
];

/// FTS5 keeps an index in shadow tables (`offerings_fts_data`, `_idx`,
/// `_content`, `_docsize`, `_config`); the update hook reports those.
fn entry(table: &str) -> Option<&'static (&'static str, &'static [WorkspaceChange], Owner)> {
    // A written settings key (`settings/<key>`) is a change of `settings`.
    let table = if table.starts_with("settings/") {
        "settings"
    } else {
        table
    };
    TABLES
        .iter()
        .find(|(name, _, _)| *name == table)
        .or_else(|| {
            let base = ["_data", "_idx", "_content", "_docsize", "_config"]
                .iter()
                .find_map(|suffix| table.strip_suffix(suffix))?;
            TABLES
                .iter()
                .find(|(name, _, _)| *name == base && name.ends_with("_fts"))
        })
}

pub(crate) fn table_changes(table: &str) -> &[WorkspaceChange] {
    entry(table).map_or(&WorkspaceChange::ALL, |(_, feeds, _)| *feeds)
}

/// The tables of a catalog commit that are not the catalog's own, which is
/// announced by year, nor its freshness record.
pub(crate) fn beside_catalog(tables: BTreeSet<String>) -> BTreeSet<String> {
    tables
        .into_iter()
        .filter(|table| {
            table_changes(table)
                .iter()
                .any(|change| !matches!(change, Finder | Freshness))
        })
        .collect()
}

/// The change names a commit to `tables` produces, sorted.
pub fn changes_for(tables: &BTreeSet<String>) -> BTreeSet<WorkspaceChange> {
    let mut changes = BTreeSet::new();
    for table in tables {
        changes.extend(table_changes(table).iter().copied());
    }
    changes
}

/// Whether a commit to `tables` changed rows cloud sync captures.
pub fn touches_user_data(tables: &BTreeSet<String>) -> bool {
    tables
        .iter()
        .any(|table| entry(table).is_none_or(|(_, _, owner)| *owner == Owner::User))
}

#[cfg(test)]
#[path = "../tests/data__table_changes.rs"]
mod tests;
