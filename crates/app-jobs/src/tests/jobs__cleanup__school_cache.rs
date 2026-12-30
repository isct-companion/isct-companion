use super::*;
use app_local::store::{sync_state::Commit, DataStore};
use app_rules::freshness::{due, Due, Outcome};
use rusqlite::params;
use serde_json::json;

fn commit(connection: &Connection, key: &Key, at: DateTime<Utc>) {
    sync_state::commit(
        connection,
        key,
        Commit {
            validator: None,
            outcome: Outcome::Complete,
            message: None,
        },
        at,
    )
    .unwrap();
}

fn course(store: &DataStore, lms_id: i64) {
    let value = json!({"id": format!("lms-course:{lms_id}"), "lmsId": lms_id,
        "year": 2025, "quarters": ["1Q"], "rev": 1,
        "sections": [{"id": 1, "title": "Week 1", "bodyHtml": "<p>Welcome</p>"}]});
    app_local::test_support::seed(store, "lms_courses", &value);
    let item = json!({"id": format!("lms-item:{lms_id}0"), "cmid": lms_id * 10,
        "lmsCourseId": lms_id, "name": "Notes", "rev": 1, "bodyHtml": "<p>Notes</p>",
        "resourceUrl": "https://lms.s.isct.ac.jp/2025/notes.pdf",
        "folderFiles": [{"name": "a.pdf", "url": "https://lms.s.isct.ac.jp/2025/a.pdf"}]});
    app_local::test_support::seed(store, "lms_items", &item);
}

fn item(store: &DataStore, id: &str) -> Value {
    let rows = store.table_rows("lms_items").unwrap();
    app_local::test_support::row(&rows, id).clone()
}

/// Past course details and old run records go, each
/// key reading as missing afterwards; anything opened recently stays, and a
/// second pass the same day does nothing.
#[test]
fn gc_drops_unused_content_and_invalidates_its_key_but_keeps_recently_used_keys() {
    let store = app_local::test_support::data("isct-sync-gc");
    let now: DateTime<Utc> = "2026-10-20T03:00:00Z".parse().unwrap();
    let days = |n: i64| now - Duration::days(n);
    let connection = store.test_connection();
    // Courses 7 and 8 are from the previous academic year; 8 was opened
    // ten days ago.
    for lms_id in [7, 8] {
        course(&store, lms_id);
        commit(&connection, &Key::new(Dataset::LmsCourse, lms_id.to_string()), days(200));
    }
    sync_state::touch(&connection, &[Key::new(Dataset::LmsCourse, "8")], days(10)).unwrap();
    for (run, finished) in [("old", days(31)), ("recent", days(1))] {
        connection
            .execute(
                "INSERT INTO sync_runs(run,dataset,key,started_at,finished_at,outcome)
                 VALUES(?1,'kyomu.page','gpa',?2,?2,'complete')",
                params![run, finished.to_rfc3339()],
            )
            .unwrap();
    }

    let report = store
        .write(None, |transaction| gc(transaction, now))
        .unwrap();
    assert_eq!(
        report,
        GcReport {
            ran: true,
            courses_stripped: 1,
            runs_deleted: 1,
        }
    );

    let stripped = item(&store, "lms-item:70");
    assert_eq!(stripped["bodyHtml"], Value::Null);
    assert_eq!(stripped["resourceUrl"], Value::Null);
    assert_eq!(stripped["folderFiles"], Value::Null);
    assert_eq!(stripped["name"], "Notes");
    let section = &lms_course(&connection, 7).unwrap().unwrap()["sections"][0];
    assert_eq!(section["title"], "Week 1");
    assert!(section.get("bodyHtml").is_none());
    let hash: String = connection
        .query_row("SELECT hash FROM lms_items WHERE id='lms-item:70'", [], |row| row.get(0))
        .unwrap();
    assert!(!hash.is_empty());
    let state = |dataset: Dataset, key: &str| {
        sync_state::get(&connection, &Key::new(dataset, key))
            .unwrap()
            .unwrap()
    };
    let missing =
        |dataset: Dataset, key: &str| due(Some(&state(dataset, key)), None, now) == Due::Missing;
    assert!(missing(Dataset::LmsCourse, "7"));

    // Recently opened keys keep their content and freshness.
    let kept = item(&store, "lms-item:80");
    assert_eq!(kept["bodyHtml"], "<p>Notes</p>");
    assert!(!missing(Dataset::LmsCourse, "8"));
    let runs: Vec<String> = connection
        .prepare("SELECT run FROM sync_runs WHERE dataset='kyomu.page'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(runs, ["recent"]);

    // At most once a day.
    assert_eq!(
        store
            .write(None, |transaction| gc(transaction, now + Duration::hours(23)))
            .unwrap(),
        GcReport::default()
    );
}
