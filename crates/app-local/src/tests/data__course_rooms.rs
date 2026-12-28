use super::*;
use crate::test_support::offering;

/// CAP.H204 moved without a syllabus update-date change between these two releases.
#[test]
fn published_room_change_reaches_the_store_once() {
    let old = offering(
        include_str!("../../../app-core/tests/fixtures/subscriptions/data/2026/before.json"),
        "202602729",
    );
    let new = offering(
        include_str!("../../../app-core/tests/fixtures/subscriptions/data/2026/after.json"),
        "202602729",
    );
    let mut connection = migrations::open_in_memory().unwrap();
    commit_on(&mut connection, |tx| {
        DataStore::catalog_upsert_offerings_in(tx, [old.clone()])?;
        let before = course_merge::offerings_by_id(tx, ["202602729"])?;
        DataStore::catalog_upsert_offerings_in(tx, [new.clone()])?;
        record_changes(tx, &before)?;
        let after = course_merge::offerings_by_id(tx, ["202602729"])?;
        record_changes(tx, &after)?;
        let notices = changes(tx)?;
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].rooms, [("M-157".to_owned(), "M-103".to_owned())]);
        // However often one import lists the course, search has it once.
        DataStore::catalog_upsert_offerings_in(tx, [old, new])?;
        let indexed: i64 =
            tx.query_row("SELECT COUNT(*) FROM offerings_fts", [], |row| row.get(0))?;
        assert_eq!(indexed, 1);
        Ok::<_, DataError>(())
    })
    .unwrap();
}
