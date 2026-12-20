#![allow(clippy::unwrap_used)]
use super::*;
pub fn insert_school_assignment(store: &DataStore) {
    insert_assignment(store, "assignment-1", 42, "2026-10-06T00:00:00Z");
}

pub fn insert_assignment(store: &DataStore, id: &str, lms_id: u32, updated_at: &str) {
    let mut connection = store.test_connection();
    let transaction = connection.transaction().unwrap();
    upsert_row(
        &transaction,
        "assignments",
        &json!({
            "id":id, "kind":"assignment", "courseId":"course-1",
            "title":"Work", "details":"", "dueAt":null,
            "sourceKey":format!("lms:default:assignment:{lms_id}"), "source":{"provider":"lms"},
            "rev":1, "updatedAt":updated_at, "updatedBy":"lms"
        }),
        true,
    )
    .unwrap();
    transaction.commit().unwrap();
}
