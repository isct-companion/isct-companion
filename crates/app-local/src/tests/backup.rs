use super::*;
use crate::store::WorkspaceChangeSource;
use crate::test_support::backup::Fixture;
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
    let snapshot = |url: &str, enabled: bool| {
        fixture.store.put_user_record("subscriptions", json!({
            "id":"subscription:public:calendar", "kind":"calendar", "enabled":enabled, "url":url
        })).unwrap();
        fixture.backup.snapshot().unwrap()
    };
    // A row stored by 1.4.2 names the former index; its `url` is never read,
    // so it is no change to restore.
    let selected = snapshot(
        "https://raw.githubusercontent.com/isct-companion/Isct-Data/main/index.json",
        false,
    );
    let head = snapshot(PUBLIC_INDEX, true);
    let preview = fixture.backup.preview(&selected, Some(&head)).unwrap();
    let fields = &preview.sections[0].items[0].fields;
    assert_eq!(fields.len(), 1);
    assert!(fields[0].name.is_none());
    fixture
        .backup
        .restore_from_head(&selected, &head, WorkspaceChangeSource::CloudRestore)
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
        let mut connection = fixture.store.test_connection();
        let tx = connection.transaction().unwrap();
        let id = crate::store::resolve_course_id(&tx, "lms", "42", 2026, Some("202602440"), None)
            .unwrap();
        tx.commit().unwrap();
        format!("{id}-weekly-0-2026-10-05")
    };
    let origin_key = session(&origin);
    let restoring_key = session(&restoring);
    assert_ne!(origin_key, restoring_key);
    let mark = |id, kind| {
        origin.store.put_user_record("schedule_overrides", json!({
            "id":id, "targetKey":origin_key, "targetKind":"course", "mark":kind, "hidden":false
        })).unwrap();
    };
    let check_mark = |fixture: &Fixture, target: &str| {
        let workspace = fixture.store.load_workspace().unwrap();
        let rows = workspace["scheduleOverrides"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["targetKey"], target);
        assert_eq!(row["id"], "original");
        assert_eq!(row["mark"], "exam");
        assert!(row["deletedAt"].is_null());
        assert!(fixture.events().is_empty());
    };
    mark("original", "exam");
    let selected = origin.backup.snapshot().unwrap();
    restoring.sync_in(&selected);

    // The other device deleted the original and edited the same class again.
    origin
        .store
        .delete_user_record("schedule_overrides", "original")
        .unwrap();
    mark("later", "class");
    mark("later", "quiz");
    origin.add_event("added after the selected version");
    let head = origin.backup.snapshot().unwrap();
    check_mark(&restoring, &restoring_key);
    restoring
        .backup
        .restore_from_head(&selected, &head, WorkspaceChangeSource::CloudRestore)
        .unwrap();

    check_mark(&restoring, &restoring_key);
    origin.sync_in(&restoring.backup.snapshot().unwrap());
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
        .apply(&invalid, WorkspaceChangeSource::CloudSync)
        .is_err());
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
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
