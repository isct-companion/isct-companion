use super::*;
use crate::merge::order::compare;
use serde_json::json;
fn record(at: &str, rev: u64, device: &str) -> Value {
    json!({"id":"a", "updatedAt":at,"rev":rev,"updatedBy":device})
}
#[test]
fn later_revision_survives_a_clock_moving_backwards() {
    assert!(compare(
        &record("2020-01-01T00:00:00Z", 8, "phone"),
        &record("2030-01-01T00:00:00Z", 7, "laptop")
    )
    .is_gt());
}
#[test]
fn a_copy_never_removes_records_it_lacks_and_drops_legacy_fields() {
    // Schema 6 copies carried notes and restore generations; a newer
    // generation used to replace the other copy wholesale.
    let legacy = json!({"exportedAt":"2026-01-01T00:00:00Z","sync":{"workspaceId":"a","generation":{"counter":9,"id":"g"}},"tables":{},"localNotes":[{"id":"n"}]});
    let local = json!({"tables":{"personal_events":[record("2026-01-02T00:00:00Z", 1, "phone")]}});
    let merged = merge(&legacy, &local);
    assert_eq!(merged["tables"], merge(&local, &legacy)["tables"]);
    assert_eq!(
        merged["tables"]["personal_events"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        merged["schemaVersion"],
        crate::workspace::backup::BACKUP_SCHEMA_VERSION
    );
    assert_eq!(merged["exportedAt"], "2026-01-01T00:00:00Z");
    for field in ["sync", "localNotes"] {
        assert!(merged.get(field).is_none(), "{field}");
    }
    // The fingerprint counts records only, not when or by whom a copy was made.
    let mut later = merged.clone();
    later["exportedAt"] = json!("2026-02-01T00:00:00Z");
    assert_eq!(version(&merged).unwrap(), version(&later).unwrap());
    assert_eq!(version(&merged).unwrap(), version(&local).unwrap());
}
#[test]
fn edits_deletes_and_ties_converge() {
    let old = record("2026-01-01T00:00:00Z", 1, "z");
    let edit = record("2026-01-02T00:00:00Z", 2, "a");
    assert!(compare(&edit, &old).is_gt());
    let mut deleted = old.clone();
    deleted["deletedAt"] = json!("2026-01-03T00:00:00Z");
    deleted["rev"] = json!(3);
    assert!(compare(&deleted, &edit).is_gt());
    let revived = record("2026-01-04T00:00:00Z", 4, "a");
    assert!(compare(&revived, &deleted).is_gt());
    assert!(compare(&record("2026-01-02T09:00:00+09:00", 3, "a"), &edit).is_gt());
    assert!(compare(&record("2026-01-02T00:00:00Z", 2, "b"), &edit).is_gt());
    let a = json!({"tables":{"personal_events":[deleted],"settings":[{"key":"devicePreferences","value":{"density":"compact"}}]}});
    let b = json!({"tables":{"personal_events":[revived,{"id":"b","updatedAt":"2026-01-01T00:00:00Z"}]}});
    assert_eq!(merge(&a, &b), merge(&b, &a));
    assert_eq!(
        merge(&a, &b)["tables"]["personal_events"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(merge(&a, &b)["tables"]["settings"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(merge(&a, &b), merge(&merge(&a, &b), &b));

    // Three offline edits of one setting converge in either grouping.
    let theme = |value: &str, at: &str| json!({"tables":{"settings":[{"key":"preference.theme","value":value,"rev":5,"updatedAt":at,"updatedBy":value}]}});
    let moss = theme("moss", "2026-01-02T00:00:00Z");
    let sky = theme("sky", "2026-01-01T00:00:00Z");
    let met = merge(&moss, &sky);
    assert_eq!(met, merge(&sky, &moss));
    assert_eq!(met["tables"]["settings"][0]["value"], "moss");
    let third = theme("warm", "2026-01-03T00:00:00Z");
    let joined = merge(&met, &third);
    assert_eq!(joined, merge(&moss, &merge(&sky, &third)));
    assert_eq!(
        joined["tables"]["settings"][0],
        third["tables"]["settings"][0]
    );
    assert_eq!(merge(&met, &sky), met);
}

/// One edit as a device of format 2 sent it (its course by external key) and
/// as an upgraded device wrote it back (by formal id) differ in nothing else:
/// whichever side it comes from, the formal copy is kept, so the cloud copy
/// converts and every device merges to the same one.
#[test]
fn of_two_copies_of_one_edit_the_one_naming_a_formal_course_wins() {
    let plan = |course: &str| {
        serde_json::json!({"id": "plan", "rev": 2, "updatedAt": "2026-10-01T00:00:00Z",
            "updatedBy": "device-a", "kind": "plan-item", "termId": "2026-1Q",
            "courseId": course, "state": "planned"})
    };
    let external = plan("offering:2026:202601691");
    let formal = plan("8892d064.2026.202601691");
    assert!(compare(&formal, &external).is_gt());
    assert!(compare(&external, &formal).is_lt());
    let document = |row: &Value| {
        merge(
            &serde_json::json!({"tables": {"plan_items": [row]}}),
            &serde_json::json!({}),
        )
    };
    for (a, b) in [(&external, &formal), (&formal, &external)] {
        let merged = merge(&document(a), &document(b));
        assert_eq!(
            merged["tables"]["plan_items"][0]["courseId"],
            formal["courseId"]
        );
    }
}
