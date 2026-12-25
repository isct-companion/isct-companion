use super::*;
use serde_json::json;
use std::sync::Mutex;

/// A complete workspace document whose personal events are `events`.
fn document(events: Value) -> Value {
    let partial =
        json!({"exportedAt": "2026-01-01T00:00:00Z", "tables": {"personal_events": events}});
    cloud::merge(&partial, &partial)
}

fn event(id: &str) -> Value {
    json!({"id": id, "rev": 1, "updatedAt": "2026-01-01T00:00:00Z", "updatedBy": "device"})
}

fn event_ids(document: &Value) -> Vec<&str> {
    document["tables"]["personal_events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|event| event["id"].as_str())
        .collect()
}

fn save(
    document: Value,
    device: &str,
    name: Option<&str>,
    current: Option<&CloudWorkspaceFile>,
) -> Result<CloudWorkspaceFile, DocumentError> {
    make_workspace_file(
        document,
        device,
        name,
        current,
        UploadKind::Sync,
        app_infra::clock::now(),
    )
}

fn days_ago(file: &mut CloudWorkspaceFile, days: i64) {
    file.updated_at = (app_infra::clock::now() - chrono::Duration::days(days)).to_rfc3339();
}

fn saved_edits(file: &CloudWorkspaceFile) -> Vec<i64> {
    file.previous
        .iter()
        .map(|old| old.document["edit"].as_i64().unwrap())
        .collect()
}

#[test]
fn the_history_window_runs_from_the_first_overwrite_across_devices() {
    use chrono::Duration;
    let start = app_infra::clock::now();
    let write = |edit, seconds, device, remote: &CloudWorkspaceFile| {
        make_workspace_file(
            json!({"edit":edit}),
            device,
            None,
            Some(remote),
            UploadKind::Sync,
            start + Duration::seconds(seconds),
        )
        .unwrap()
    };
    let mut file = save(json!({"edit":0}), "Phone", None, None).unwrap();
    days_ago(&mut file, 10);
    for (edit, seconds, device, expected) in [
        (1, 0, "Phone", vec![0]),
        (2, 299, "Mac", vec![0]),
        (3, 300, "Phone", vec![2, 0]),
        (4, 301, "Mac", vec![2, 0]),
        // A writer behind the last one must not discard the newer copy.
        (5, 300, "Phone", vec![4, 2, 0]),
    ] {
        file = write(edit, seconds, device, &file);
        assert_eq!(saved_edits(&file), expected, "after edit {edit}");
        assert_eq!(file.document["edit"], edit);
    }
}

#[test]
fn keep_the_last_twenty_revisions_even_with_equal_missing_or_skewed_dates() {
    let mut file = save(json!({"edit":0}), "Phone", Some("Phone"), None).unwrap();
    days_ago(&mut file, 60);
    let start = app_infra::clock::now();
    for edit in 1..=45 {
        if edit >= 39 {
            file.updated_at = match edit {
                40 => "unknown",
                41 => "2099-01-01T12:00:00Z",
                _ => "2026-01-01T12:00:00Z",
            }
            .to_string();
        }
        file = make_workspace_file(
            json!({"edit":edit}),
            "Phone",
            Some("Phone"),
            Some(&file),
            UploadKind::Sync,
            start + chrono::Duration::minutes(5 * edit),
        )
        .unwrap();
        assert_eq!(
            saved_edits(&file),
            ((edit - 20).max(0)..edit).rev().collect::<Vec<_>>()
        );
    }
    assert_eq!(file.version_document(26).unwrap()["edit"], 25);
    assert!(file.version_document(25).is_none());
    assert!(file
        .previous
        .iter()
        .all(|old| old.previous.is_empty() && old.checkpoints.is_empty()));
}

#[test]
fn retained_history_stays_flat_and_restore_rotates_current() {
    let mut file = save(json!({"value":1}), "Laptop", Some("Laptop"), None).unwrap();
    days_ago(&mut file, 6);
    for value in 2..=6 {
        file = save(json!({"value":value}), "Phone", Some("Phone"), Some(&file)).unwrap();
        days_ago(&mut file, 7 - value);
        assert_eq!(file.previous.len(), (value - 1) as usize);
        assert!(file.previous.iter().all(|old| old.previous.is_empty()));
    }
    assert_eq!(file.previous[0].document["value"], 5);
    assert_eq!(file.previous[1].document["value"], 4);
    let restored = save(
        file.previous[1].document.clone(),
        "Laptop",
        Some("Laptop"),
        Some(&file),
    )
    .unwrap();
    assert_eq!(restored.document["value"], 4);
    assert_eq!(restored.previous[0].document["value"], 6);
    assert_eq!(restored.previous.len(), 6);
    let mut skewed = restored.clone();
    days_ago(&mut skewed, 90);
    let next = save(json!({"value":7}), "Laptop", None, Some(&skewed)).unwrap();
    assert_eq!(next.previous[0].document, skewed.document); // a skewed clock starts a fresh group
}

#[test]
fn an_envelope_that_would_not_fit_drops_its_oldest_history_first() {
    let large = "x".repeat(MAX_DOCUMENT_BYTES / 3);
    let mut file = save(json!({"value":0,"pad":large}), "Laptop", None, None).unwrap();
    for value in 1..=3 {
        days_ago(&mut file, 4 - value);
        file = save(
            json!({"value":value,"pad":large}),
            "Laptop",
            None,
            Some(&file),
        )
        .unwrap();
    }
    assert!(serde_json::to_vec(&file).unwrap().len() <= MAX_DOCUMENT_BYTES);
    let kept = file
        .previous
        .iter()
        .map(|old| old.document["value"].as_i64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(kept, [2], "the copy just replaced stays, older ones go");
}

struct ConflictOnce {
    state: Mutex<ConflictState>,
}

struct ConflictState {
    remote: CloudWorkspaceFile,
    replacement: CloudWorkspaceFile,
    writes: usize,
    saved: Option<CloudWorkspaceFile>,
}

impl WorkspaceTransport for ConflictOnce {
    fn read<'a>(
        &'a self,
        _provider: CloudProvider,
    ) -> DocumentFuture<'a, Option<CloudWorkspaceFile>> {
        Box::pin(async move { Ok(Some(self.state.lock().unwrap().remote.clone())) })
    }

    fn write<'a>(
        &'a self,
        _provider: CloudProvider,
        file: &'a CloudWorkspaceFile,
        _expected: Option<&'a CloudWorkspaceFile>,
    ) -> DocumentFuture<'a, ()> {
        Box::pin(async move {
            let mut state = self.state.lock().unwrap();
            state.writes += 1;
            if state.writes == 1 {
                state.remote = state.replacement.clone();
                return Err(DocumentError::Conflict);
            }
            state.saved = Some(file.clone());
            Ok(())
        })
    }

    fn disconnect(&self, _provider: CloudProvider) -> Result<(), DocumentError> {
        Ok(())
    }
}

#[tokio::test]
async fn conflict_retry_merges_the_new_remote_before_writing() {
    let first = save(
        document(json!([event("first-remote")])),
        "remote",
        None,
        None,
    )
    .unwrap();
    let mut replacement = save(
        document(json!([event("outdated")])),
        "remote",
        None,
        Some(&first),
    )
    .unwrap();
    // The second read finds a readable pre-migration copy and a second
    // Drive file. Both contribute records to the new envelope.
    replacement.format_version = 2;
    replacement.document["schemaVersion"] = 8.into();
    replacement.siblings.push(document(json!([
        event("first-remote"),
        event("late-remote")
    ])));
    let transport = ConflictOnce {
        state: Mutex::new(ConflictState {
            remote: first,
            replacement,
            writes: 0,
            saved: None,
        }),
    };
    let merged = merge_and_push(
        &transport,
        CloudProvider::GoogleDrive,
        &document(json!([event("local")])),
        "local-device",
        Some("Laptop"),
        UploadKind::Sync,
    )
    .await
    .unwrap();

    assert_eq!(
        event_ids(&merged),
        ["first-remote", "late-remote", "local", "outdated"]
    );
    let state = transport.state.lock().unwrap();
    assert_eq!(state.writes, 2);
    let saved = state.saved.as_ref().unwrap();
    assert_eq!(saved.document, merged);
    assert_eq!(saved.format_version, 3);
    assert_eq!(saved.previous[0].document, state.replacement.document);
}

#[tokio::test]
async fn exhausted_remote_revision_returns_before_writing() {
    let original = document(json!([]));
    let normalized = cloud::merge(&original, &original);
    let mut remote = save(normalized.clone(), "remote", None, None).unwrap();
    remote.revision = u64::MAX;
    let transport = ConflictOnce {
        state: Mutex::new(ConflictState {
            replacement: remote.clone(),
            remote,
            writes: 0,
            saved: None,
        }),
    };

    let unchanged = merge_and_push(
        &transport,
        CloudProvider::GoogleDrive,
        &normalized,
        "local-device",
        Some("Laptop"),
        UploadKind::Sync,
    )
    .await
    .unwrap();
    assert_eq!(unchanged, normalized);
    assert_eq!(transport.state.lock().unwrap().writes, 0);

    let error = merge_and_push(
        &transport,
        CloudProvider::GoogleDrive,
        &document(json!([event("local")])),
        "local-device",
        Some("Laptop"),
        UploadKind::Sync,
    )
    .await
    .unwrap_err();

    assert_eq!(error, DocumentError::RevisionExhausted);
    assert_eq!(transport.state.lock().unwrap().writes, 0);
}

/// An object store that keeps one object per provider and bumps its tag on
/// every accepted write, like CloudKit's record change tag.
#[derive(Default)]
struct Objects {
    stored: Mutex<Option<StoredObject>>,
    writes: Mutex<Vec<Option<String>>>,
}

impl ObjectStore for Objects {
    fn read<'a>(&'a self, _provider: CloudProvider) -> DocumentFuture<'a, Option<StoredObject>> {
        Box::pin(async move { Ok(self.stored.lock().unwrap().clone()) })
    }

    fn write<'a>(
        &'a self,
        _provider: CloudProvider,
        bytes: Vec<u8>,
        expected: Option<String>,
    ) -> DocumentFuture<'a, ()> {
        Box::pin(async move {
            self.writes.lock().unwrap().push(expected.clone());
            let mut stored = self.stored.lock().unwrap();
            if stored.as_ref().map(|object| object.tag.clone()) != expected {
                return Err(DocumentError::Conflict);
            }
            let tag = format!("tag-{}", self.writes.lock().unwrap().len());
            *stored = Some(StoredObject { bytes, tag });
            Ok(())
        })
    }

    fn disconnect(&self, _provider: CloudProvider) -> Result<(), DocumentError> {
        Ok(())
    }
}

#[tokio::test]
async fn tagged_writes_carry_the_tag_read_with_the_expected_revision() {
    let cloud = DocumentCloud::new(
        TaggedWorkspace::new(Objects::default()),
        Some("iPhone".into()),
    );
    let provider = CloudProvider::Icloud;

    // First copy: created only if nothing exists, then a second device's
    // edit is conditional on the tag of the copy it read.
    cloud
        .merge_and_push(
            provider,
            &document(json!([event("mac")])),
            "mac",
            UploadKind::Sync,
        )
        .await
        .unwrap();
    let stale = cloud.transport().read(provider).await.unwrap().unwrap();
    let merged = cloud
        .merge_and_push(
            provider,
            &document(json!([event("phone")])),
            "phone",
            UploadKind::Sync,
        )
        .await
        .unwrap();
    assert_eq!(event_ids(&merged), ["mac", "phone"]);
    let store = cloud.transport().store();
    assert_eq!(*store.writes.lock().unwrap(), [None, Some("tag-1".into())]);
    let versions = cloud.versions(provider).await.unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].device, "iPhone");

    // A later read must not lend its tag to a stale conditional write.
    let workspace = cloud.transport();
    let current = workspace.read(provider).await.unwrap().unwrap();
    assert_eq!(
        workspace.write(provider, &current, Some(&stale)).await,
        Err(DocumentError::Conflict)
    );
    assert_eq!(
        store.writes.lock().unwrap().last(),
        Some(&Some("tag-1".into()))
    );
}

/// Cloud format 3 (`approach/course-internal-id`). The first
/// upgraded device to read a copy of format 2 writes format 3 and keeps the
/// copy it replaced, format 2 as it was, in the history a restore reads. A
/// reader meets a copy of a format newer than its own the way an app of
/// format 2 meets one of 3: the read fails before any merge, and nothing is
/// written over it.
#[tokio::test]
async fn an_upgraded_device_writes_format_3_and_an_older_reader_never_overwrites_it() {
    let provider = CloudProvider::GoogleDrive;
    let stored = |file: &CloudWorkspaceFile| {
        Some(StoredObject {
            bytes: serde_json::to_vec(file).unwrap(),
            tag: "tag-0".into(),
        })
    };
    let mut older = save(document(json!([event("old")])), "old-app", None, None).unwrap();
    older.format_version = 2;
    let cloud = DocumentCloud::new(TaggedWorkspace::new(Objects::default()), None);
    *cloud.transport().store().stored.lock().unwrap() = stored(&older);
    cloud
        .merge_and_push(
            provider,
            &document(json!([event("new")])),
            "new-app",
            UploadKind::Sync,
        )
        .await
        .unwrap();
    let written = cloud.transport().read(provider).await.unwrap().unwrap();
    assert_eq!(written.format_version, 3);
    assert_eq!(event_ids(&written.document), ["new", "old"]);
    assert_eq!(written.previous[0].format_version, 2);
    assert_eq!(
        event_ids(written.version_document(older.revision).unwrap()),
        ["old"]
    );

    let mut newer = written.clone();
    newer.format_version = CLOUD_FORMAT_VERSION + 1;
    let cloud = DocumentCloud::new(TaggedWorkspace::new(Objects::default()), None);
    *cloud.transport().store().stored.lock().unwrap() = stored(&newer);
    let error = merge_and_push(
        cloud.transport(),
        provider,
        &document(json!([event("stale")])),
        "old-app",
        None,
        UploadKind::Sync,
    )
    .await
    .unwrap_err();
    assert_eq!(error, DocumentError::InvalidFormat);
    assert!(cloud.transport().store().writes.lock().unwrap().is_empty());
    assert_eq!(
        *cloud.transport().store().stored.lock().unwrap(),
        stored(&newer)
    );
}
