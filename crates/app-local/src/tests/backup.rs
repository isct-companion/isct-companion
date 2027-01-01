use super::*;
use crate::store::WorkspaceChangeSource;
use crate::test_support::{backup::Fixture, sync};
use app_rules::workspace::{checks::read_draft, contracts::PersonalEvent};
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
    let (workspace, _) = fixture.store.load_reads().unwrap();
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

#[test]
fn a_rolled_back_edit_cannot_leak_from_the_writer_into_the_next_commit() {
    let fixture = Fixture::default();
    fixture.add_event("original");
    let before = fixture.store.document_info().unwrap();
    let result=fixture.store.workspace_write(WorkspaceChangeSource::UserIntent,&[],|write,_,_|{
        let event: PersonalEvent = read_draft("personal_events", json!({"title":"cancelled","kind":"event","termId":"2026-3Q","room":"","days":[1],"startTime":"10:00","endTime":"11:00"}))?;
        write.save(&event)?;
        Err::<(),_>(crate::store::DataError::storage("cancelled"))
    });
    assert!(result.is_err());
    assert_eq!(fixture.store.document_info().unwrap(), before);
    fixture.add_event("next");
    let mut doc = fixture.store.user_document().unwrap();
    assert_eq!(
        app_rules::merge::document::version(&mut doc),
        fixture.store.document_info().unwrap().0
    );
    assert_eq!(fixture.events(), ["next", "original"]);
}

#[test]
fn a_checkpoint_preserves_history_and_an_incomplete_tail_is_refused() {
    let fixture = Fixture::default();
    for index in 0..129 {
        fixture.add_event(&index.to_string());
    }
    let mut doc = fixture.store.user_document().unwrap();
    let rows = app_rules::merge::document::records_at(
        &mut doc,
        "personal_events",
        app_infra::clock::now(),
    )
    .unwrap();
    assert_eq!(rows.len(), 129);
    let sql = fixture.store.test_connection();
    let count: i64 = sql
        .query_row("SELECT count(*) FROM user_changes", [], |row| row.get(0))
        .unwrap();
    assert!(count < 128);
    sql.execute(
        "UPDATE user_changes SET data=x'' WHERE seq=(SELECT max(seq) FROM user_changes)",
        [],
    )
    .unwrap();
    assert!(fixture.store.user_document().is_err());
}

#[test]
fn every_supported_backup_restores_an_event_without_replacing_the_device() {
    use app_rules::workspace::backup::{BACKUP_SCHEMA_VERSION, MIN_BACKUP_SCHEMA_VERSION};
    let source = Fixture::default();
    source.add_event("Earlier");
    let original = source.backup.snapshot().unwrap();
    for schema in MIN_BACKUP_SCHEMA_VERSION..=BACKUP_SCHEMA_VERSION {
        let mut copy = original.clone();
        copy["schemaVersion"] = json!(schema);
        if schema < 12 {
            copy.as_object_mut().unwrap().remove("unread");
        }
        if schema < 10 {
            copy["tables"]
                .as_object_mut()
                .unwrap()
                .remove("session_records");
            copy["tables"]["personal_events"][0]
                .as_object_mut()
                .unwrap()
                .remove("history");
        }
        let target = Fixture::default();
        let device = target.backup.device_id().unwrap();
        target
            .backup
            .restore(&copy, WorkspaceChangeSource::CloudRestore)
            .unwrap();
        assert_eq!(target.backup.device_id().unwrap(), device);
        assert_eq!(target.events(), ["Earlier"], "schema {schema}");
        let restored = target.backup.snapshot().unwrap();
        assert_eq!(
            restored["tables"]["personal_events"][0]["id"],
            copy["tables"]["personal_events"][0]["id"]
        );
    }
}

#[test]
fn a_snapshot_with_unsupported_or_missing_data_cannot_partially_restore() {
    let target = Fixture::default();
    let mut table = target.backup.snapshot().unwrap();
    let mut setting = table.clone();
    table["tables"]["future"] = json!([]);
    setting["tables"]["settings"][0]["key"] = json!("preference.future");
    let mut damaged = target.backup.snapshot().unwrap();
    damaged["unread"] = json!([{"table":"personal_events"}]);
    target.add_event("Keep");
    let before = target.backup.document_info().unwrap();
    let mut missing = damaged.clone();
    missing.as_object_mut().unwrap().remove("unread");
    assert!(BackupService::validate(&missing).is_err());
    for copy in [table, setting, damaged, missing] {
        assert!(target
            .backup
            .restore(&copy, WorkspaceChangeSource::CloudRestore)
            .is_err());
        assert_eq!(target.backup.document_info().unwrap(), before);
        assert_eq!(target.events(), ["Keep"]);
    }
}
