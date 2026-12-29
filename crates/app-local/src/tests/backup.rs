use super::*;
use crate::store::WorkspaceChangeSource;
use crate::test_support::{backup::Fixture, sync};
use automerge::AutoCommit;
use serde_json::json;

#[test]
fn backup_roundtrip_preserves_records_identity_and_later_edits() {
    let source = Fixture::default();
    source.add_event("original");
    let document = source.backup.snapshot().unwrap();
    BackupService::validate(&document).unwrap();
    let target = Fixture::default();
    let identity = target.backup.device_id().unwrap();
    target.sync_in(&document);
    assert_eq!(target.events(), ["original"]);
    assert_eq!(target.backup.device_id().unwrap(), identity);
    target.add_event("edited while remote request was running");
    target.sync_in(&document);
    assert_eq!(target.events().len(), 2);
}

#[test]
fn subscription_restore_previews_only_the_switch() {
    use app_rules::freshness::reference::{followed, PUBLIC_INDEX};

    let fixture = Fixture::default();
    let snapshot = |url: &str, enabled: bool| -> AutoCommit {
        fixture.store.put_user_record("subscriptions", json!({
            "id":"subscription:public:calendar", "kind":"calendar", "enabled":enabled, "url":url
        })).unwrap();
        fixture.store.user_document().unwrap()
    };
    // A row stored by 1.4.2 names the former index; its `url` is never read,
    // so it is no change to restore.
    let mut selected = snapshot(
        "https://raw.githubusercontent.com/isct-companion/Isct-Data/main/index.json",
        false,
    );
    snapshot(PUBLIC_INDEX, true);
    let preview = fixture
        .store
        .preview_restore(selected.fork(), None)
        .unwrap();
    let fields = &preview.sections[0].items[0].fields;
    assert_eq!(fields.len(), 1);
    assert!(fields[0].name.is_none());
    fixture
        .store
        .restore(selected, None, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    let workspace = fixture.store.load_workspace().unwrap();
    assert!(!followed(&workspace)
        .iter()
        .any(|(kind, _)| kind == "calendar"));
}

#[test]
fn history_restore_overrides_unseen_edits_to_the_same_class() {
    let origin = Fixture::default();
    let restoring = Fixture::default();
    let session = |fixture: &Fixture| {
        let id = fixture.store.write(None, |transaction| {
            crate::store::resolve_course_id(transaction, "lms", "42", 2026, Some("202602440"), None)
        });
        format!("{}-weekly-0-2026-10-05", id.unwrap())
    };
    let origin_key = session(&origin);
    let restoring_key = session(&restoring);
    assert_ne!(origin_key, restoring_key);
    let mark = |kind| {
        origin
            .store
            .put_user_record(
                "schedule_overrides",
                json!({
                    "targetKey":origin_key, "targetKind":"course", "mark":kind, "hidden":false
                }),
            )
            .unwrap();
    };
    let check_mark = |fixture: &Fixture, target: &str| {
        let workspace = fixture.store.load_workspace().unwrap();
        let rows = workspace["scheduleOverrides"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["targetKey"], target);
        assert_eq!(row["mark"], "exam");
        assert!(row["deletedAt"].is_null());
        assert!(fixture.events().is_empty());
    };
    mark("exam");
    let selected = origin.store.user_document().unwrap();
    sync(&origin.store, &restoring.store);

    // The other device deleted the original and edited the same class again.
    let id = format!("schedule_overrides:{origin_key}");
    let deleted = origin.store.delete_user_record("schedule_overrides", &id);
    assert!(deleted.unwrap());
    mark("class");
    mark("quiz");
    origin.add_event("added after the selected version");
    let head = origin.store.user_document().unwrap();
    check_mark(&restoring, &restoring_key);
    restoring
        .store
        .restore(selected, Some(head), WorkspaceChangeSource::CloudRestore)
        .unwrap();

    check_mark(&restoring, &restoring_key);
    sync(&restoring.store, &origin.store);
    check_mark(&origin, &origin_key);
}

#[test]
fn invalid_records_are_rejected_before_any_local_changes() {
    let fixture = Fixture::default();
    fixture.add_event("kept");
    let before = fixture.backup.snapshot().unwrap();
    let mut invalid = before.clone();
    invalid["tables"]["personal_events"][0]["rev"] = json!("not a revision");
    assert!(BackupService::validate(&invalid).is_err());
    assert!(fixture
        .backup
        .restore(&invalid, WorkspaceChangeSource::CloudRestore)
        .is_err());
    assert_eq!(fixture.events(), ["kept"]);
}

#[test]
fn scheduled_export_replaces_a_complete_document_in_the_same_format() {
    let fixture = Fixture::default();
    let directory = fixture.root.join("scheduled");
    let path = fixture.backup.write_scheduled(&directory).unwrap();
    fixture.add_event("second snapshot");
    assert_eq!(fixture.backup.write_scheduled(&directory).unwrap(), path);
    let document: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    BackupService::validate(&document).unwrap();
    assert_eq!(
        document["tables"]["personal_events"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(std::fs::read_dir(directory).unwrap().count(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
    }
}
