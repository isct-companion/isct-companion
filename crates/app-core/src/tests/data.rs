use app_infra::clock;
use app_local::{
    store::{assignments::*, DataError, WorkspaceChangeSource},
    test_support::{data as store, school_row},
};
use serde_json::{json, Value};
use std::{collections::BTreeSet, sync::Arc};

#[test]
fn seeing_a_recent_item_records_its_version_and_drops_entries_past_the_window() {
    let store = store("recent-seen");
    insert_school_assignment(&store);
    let fresh = clock::now().to_rfc3339();
    insert_assignment(&store, "assignment-2", 43, &fresh);
    let service = crate::workspace::WorkspaceService::new(store.clone());
    let mark = |id: &str| {
        service.apply(crate::workspace::WorkspaceIntent::MarkRecentSeen {
            list: app_rules::views::today::RecentKind::Grade,
            id: id.into(),
        })
    };
    let seen = |workspace: &Value| {
        workspace["recentSeen"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    let first = mark("assignment-1").unwrap();
    assert_eq!(seen(&first.workspace), ["grade:assignment-1"]);
    // The first entry is older than the recent window, so it cannot show
    // again and the next mark drops it; the fresh grade, once seen, no longer
    // counts as new.
    let second = mark("assignment-2").unwrap();
    assert_eq!(seen(&second.workspace), ["grade:assignment-2"]);
    assert!(
        app_rules::views::today::unseen_recent(&second.workspace, clock::now().fixed_offset())
            .is_empty()
    );
    assert!(mark("missing").is_err());
}

/// Freshness lives in sync.db, so a sync commit that only records it reaches
/// the views that read it and leaves every other view as cached: the same
/// workspace and revision. A commit to a table the view read
/// reads it again; a commit to one it did not leaves it. Only a view that
/// names `exams` reads the exam timetable and follows its commits.
#[test]
fn a_freshness_commit_refreshes_only_the_views_that_read_it() {
    use app_local::store::sync_state::Commit;
    use app_rules::freshness::{Dataset, Key, Outcome};
    let store = store("sync-records");
    let records: BTreeSet<&'static str> = ["grades"].into_iter().collect();
    let freshness: BTreeSet<&'static str> = ["freshness", "pageAvailability"].into_iter().collect();
    let (workspace, _, revision) = store.view(&records).unwrap();
    store
        .write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
            let commit = Commit {
                validator: None,
                outcome: Outcome::Complete,
                message: None,
            };
            app_local::store::sync_state::commit(
                transaction,
                &Key::new(Dataset::KyomuPage, "grades"),
                commit,
                clock::now(),
            )
        })
        .unwrap();

    let (refreshed, _, refreshed_revision) = store.view(&records).unwrap();
    assert!(Arc::ptr_eq(&workspace, &refreshed));
    assert_eq!(refreshed_revision, revision);
    let (synced, _, _) = store.view(&freshness).unwrap();
    assert!(synced["freshness"].get("kyomu.page/grades").is_some());
    assert_eq!(
        synced["pageAvailability"]["kyomu:grades"]["state"],
        "available"
    );

    let commit = |sql: String| {
        store
            .write::<_, DataError>(None, |transaction| Ok(transaction.execute_batch(&sql)?))
            .unwrap();
    };
    commit(school_row("grades", "grade:1", r#"{"id":"grade:1"}"#));
    let (rebuilt, _, _) = store.view(&records).unwrap();
    assert!(!Arc::ptr_eq(&refreshed, &rebuilt));
    assert_eq!(rebuilt["grades"].as_array().map(Vec::len), Some(1));

    commit(school_row("gpa_by_term", "gpa:1", r#"{"id":"gpa:1"}"#));
    let (kept, _, _) = store.view(&records).unwrap();
    assert!(Arc::ptr_eq(&rebuilt, &kept));
    let with_exams: BTreeSet<&'static str> = ["grades", "exams"].into_iter().collect();
    let (_, school, _) = store.view(&with_exams).unwrap();
    commit(school_row(
        "exams",
        "exam:1",
        r#"{"id":"exam:1","academicYear":2026,"level":"undergraduate","quarter":"1Q","courseCode":"CSC.T241","date":"2026-04-13","label":{"ja":"試験"},"periods":[3,4],"room":{"ja":"W9-101"},"rooms":[],"status":"scheduled","sourceIds":["notice"],"sourcePages":[1],"rev":1,"updatedAt":"2026-10-01T00:00:00Z","updatedBy":"kyomu"}"#,
    ));
    let (after, _, _) = store.view(&records).unwrap();
    assert!(Arc::ptr_eq(&kept, &after));
    let (_, after_exam, _) = store.view(&with_exams).unwrap();
    assert!(!Arc::ptr_eq(&school.exams, &after_exam.exams));

    // With no calendar boundary, the cached current term follows the selection.
    crate::workspace::WorkspaceService::new(store.clone())
        .commit(crate::workspace::WorkspaceIntent::SelectTerm {
            term_id: "2099-3Q".into(),
        })
        .unwrap();
    assert_eq!(store.view(&records).unwrap().0["currentTerm"], "2099-3Q");

    // A reset drops every table, which no update hook reports.
    store.rebuild_cache().unwrap();
    let (reset, _, _) = store.view(&records).unwrap();
    assert_eq!(reset["grades"].as_array().map(Vec::len), Some(0));
}
