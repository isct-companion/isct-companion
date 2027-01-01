use super::*;
use crate::store::DataStore;

fn tables(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

/// A table missing from `TABLES` is refreshed as everything, which hides the
/// omission from every other test. Every database file is listed here, so a
/// new table fails until it says which views it feeds.
#[test]
fn every_table_in_every_database_file_says_what_it_feeds() {
    let directory = crate::test_support::made_folder("app-core-changes");
    let (store, _) = DataStore::initialize_dir(directory.clone()).unwrap();
    let names = store
        .write(None, |transaction| {
            let mut statement =
                transaction.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
            let names = statement
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok::<_, crate::store::DataError>(names)
        })
        .unwrap();
    let unlisted: Vec<_> = names
        .iter()
        .filter(|name| !name.starts_with("sqlite_") && entry(name).is_none())
        .collect();
    assert!(unlisted.is_empty(), "tables missing from TABLES: {unlisted:?}");
    // Every name a shell can receive is produced by some table.
    let produced = changes_for(&names.into_iter().collect());
    assert_eq!(produced, WorkspaceChange::ALL.into_iter().collect());
}

#[test]
fn tables_map_to_change_names_and_cloud_capture() {
    // Rows of one commit merge; the FTS index's shadow tables count as the
    // catalog they index.
    assert_eq!(
        changes_for(&tables(&["assignment_marks", "assignments", "offerings_fts_data"])),
        [Assignments, Finder].into_iter().collect()
    );
    // A run record alone changes nothing a shell shows, and no user data.
    assert!(changes_for(&tables(&["sync_runs"])).is_empty());
    assert!(!touches_user_data(&tables(&["sync_runs", "dataset_state", "grades"])));
    assert!(!touches_user_data(&tables(&[
        "settings",
        "settings/deviceId",
        "local_settings",
        "school_identity",
        "scheduled_tasks",
        "course_keys"
    ])));
    assert!(touches_user_data(&tables(&["settings", "synced_settings"])));
    let local = tables(&["user_hidden_revisions"]);
    assert!(changes_for(&local).is_empty());
    assert!(!touches_user_data(&local));
    assert!(touches_user_data(&tables(&["dataset_state", "plan_items"])));
    // An unknown table is over-refreshed and captured, never missed.
    let unknown = tables(&["catalog_staging"]);
    assert_eq!(changes_for(&unknown), WorkspaceChange::ALL.into_iter().collect());
    assert!(touches_user_data(&unknown));
}
