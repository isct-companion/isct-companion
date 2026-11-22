use super::*;
use crate::data::DataStore;
use adpt_isct::lms::{validate_assign, validate_enrolment};
use serde_json::json;

#[tokio::test]
async fn only_a_later_deadline_change_makes_a_completed_assignment_read_due_again() {
    let directory = std::env::temp_dir().join(format!("isct-lms-read-{}", uuid::Uuid::new_v4()));
    let store = DataStore::initialize_dir(directory.clone()).unwrap().0;
    let enrolment = validate_enrolment(json!({
        "language": "en",
        "courses": [{"id": 42, "fullname": "Test", "shortname": "TEST[2026]",
                     "coursecategory": "3", "viewurl": "https://lms.s.isct.ac.jp/2025/course/view.php?id=42"}],
        "timetables": []
    })).unwrap();
    let due = Utc::now().timestamp() + 86_400;
    let deadlines = |timestamp| LmsDeadlines {
        action_events: vec![json!({"instance": 7, "modulename": "assign",
            "activityname": "Essay", "timesort": timestamp, "course": {"id": 42},
            "url": "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=7"})],
        dated_events: vec![],
    };
    store
        .write(None, |tx| {
            apply_lms_enrolment(tx, &enrolment, Utc::now())?;
            apply_lms_deadlines(tx, &deadlines(due), Utc::now())
        })
        .unwrap();

    // Courses whose assignment read a change elsewhere made due
    // (`KeyState::due_marks`).
    let dirty_courses = || {
        sync_state::list(&store.test_connection(), Some(Dataset::LmsAssign))
            .unwrap()
            .into_iter()
            .filter(|state| !state.due_marks.is_empty())
            .filter_map(|state| state.key.parse::<u64>().ok())
            .collect::<Vec<_>>()
    };
    let key = Key::lms_assignments(42);
    let read = || async {
        let states = validate_assign(
            42,
            vec![json!({"cmid": 7, "submission": "graded", "grade": "85",
                                            "acceptsSubmission": false})],
        )
        .unwrap();
        lms_commit(
            &Lease::detached(&store, key.clone()),
            LmsRead::Assign(states),
        )
        .await
    };
    assert!(matches!(read().await, KeyEnd::Done { changed } if changed > 0));
    let after_own_write = dirty_courses();
    assert!(matches!(read().await, KeyEnd::Done { changed: 0 }));
    assert!(dirty_courses().is_empty());

    store
        .write(None, |tx| {
            apply_lms_deadlines(tx, &deadlines(due + 3600), Utc::now())
        })
        .unwrap();
    assert_eq!(
        dirty_courses(),
        vec![42],
        "a later deadline edit requires a read"
    );
    store
        .write(None, |tx| sync_state::fail(tx, &key, "timeout", Utc::now()))
        .unwrap();
    assert_eq!(
        dirty_courses(),
        vec![42],
        "a failed read cannot acknowledge the edit"
    );
    assert!(matches!(read().await, KeyEnd::Done { .. }));
    assert!(dirty_courses().is_empty());

    drop(store);
    std::fs::remove_dir_all(directory).unwrap();
    assert!(after_own_write.is_empty(),
            "a course should not need a second read immediately after committing its own answer: {after_own_write:?}");
}
