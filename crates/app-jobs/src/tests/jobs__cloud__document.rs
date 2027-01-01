use super::*;
use app_rules::merge::document::{field_key, records_at, version, write, Origin};
use serde_json::json;
use std::sync::Mutex;

const DRIVE: CloudProvider = CloudProvider::GoogleDrive;

/// The document of a device with one event of this title.
fn document_with(title: &str) -> AutoCommit {
    let mut doc = document::new().unwrap();
    let edit = (field_key("personal_events", title, "title"), json!(title));
    write(&mut doc, [edit], app_infra::clock::now(), title, Origin::Edit).unwrap();
    doc
}

fn events(document: &mut AutoCommit) -> Vec<String> {
    let found = records_at(document, "personal_events", app_infra::clock::now()).unwrap();
    found.into_keys().collect()
}

/// Objects as Drive keeps them: several may have one name, and only the first
/// one replaced guards the write.
#[derive(Default)]
struct Objects {
    stored: Mutex<Vec<(String, StoredObject)>>,
    writes: Mutex<Vec<(String, Vec<String>)>>,
    /// Another device's write of the document, made just before the next one.
    racing: Mutex<Option<AutoCommit>>,
}

impl Objects {
    fn put(&self, name: &str, bytes: Vec<u8>, tag: &str) {
        let object = StoredObject { bytes, tag: tag.into() };
        self.stored.lock().unwrap().push((name.into(), object));
    }

    fn tags(&self, name: &str) -> Vec<String> {
        let stored = self.stored.lock().unwrap();
        let named = stored.iter().filter(|(held, _)| held == name);
        named.map(|(_, object)| object.tag.clone()).collect()
    }
}

impl ObjectStore for Objects {
    fn read<'a>(
        &'a self,
        _provider: CloudProvider,
        name: &'a str,
    ) -> DocumentFuture<'a, Vec<StoredObject>> {
        Box::pin(async move {
            let stored = self.stored.lock().unwrap();
            let named = stored.iter().filter(|(held, _)| held == name);
            Ok(named.map(|(_, object)| object.clone()).collect())
        })
    }

    fn write<'a>(
        &'a self,
        _provider: CloudProvider,
        name: &'a str,
        bytes: Vec<u8>,
        replaces: Vec<String>,
    ) -> DocumentFuture<'a, ()> {
        Box::pin(async move {
            if let Some(mut racing) = self.racing.lock().unwrap().take() {
                self.stored.lock().unwrap().clear();
                self.put(CLOUD_FILE_NAME, racing.save(), "raced");
            }
            if let Some(first) = replaces.first() {
                if !self.tags(name).contains(first) {
                    return Err(DocumentError::Conflict);
                }
            }
            let mut stored = self.stored.lock().unwrap();
            stored.retain(|(held, object)| held != name || !replaces.contains(&object.tag));
            drop(stored);
            let mut writes = self.writes.lock().unwrap();
            writes.push((name.into(), replaces));
            self.put(name, bytes, &format!("tag-{}", writes.len()));
            Ok(())
        })
    }

    fn disconnect(&self, _provider: CloudProvider) -> Result<(), DocumentError> {
        Ok(())
    }
}

fn cloud(store: Objects) -> DocumentCloud<Objects> {
    DocumentCloud::new(store, Some("Laptop".into()))
}

/// Two devices that sync for the first time at once leave a file each on
/// Drive. The next write merges both into one, and merging the same again
/// writes nothing.
#[tokio::test]
async fn files_of_one_name_become_one_and_an_unchanged_copy_is_not_written_again() {
    let store = Objects::default();
    store.put(CLOUD_FILE_NAME, document_with("phone").save(), "a");
    store.put(CLOUD_FILE_NAME, document_with("tablet").save(), "b");
    let cloud = cloud(store);
    let mut merged = cloud
        .push(DRIVE, document_with("local"), "laptop")
        .await
        .unwrap();
    assert_eq!(events(&mut merged), ["local", "phone", "tablet"]);
    let once = [(CLOUD_FILE_NAME.to_owned(), vec!["a".to_owned(), "b".to_owned()])];
    assert_eq!(*cloud.store.writes.lock().unwrap(), once);
    let mut kept = cloud.read(DRIVE).await.unwrap().unwrap();
    assert!(kept.current);
    assert_eq!(version(&mut kept.document), version(&mut merged));

    cloud.push(DRIVE, merged, "laptop").await.unwrap();
    assert_eq!(*cloud.store.writes.lock().unwrap(), once);
}

/// A cloud that never had an old file gets one an older version cannot read,
/// or that version would start its own copy beside the document.
#[tokio::test]
async fn an_empty_cloud_is_closed_to_older_versions_too() {
    let cloud = cloud(Objects::default());
    cloud
        .push(DRIVE, document_with("local"), "laptop")
        .await
        .unwrap();
    let writes = |cloud: &DocumentCloud<Objects>| -> Vec<String> {
        let writes = cloud.store.writes.lock().unwrap();
        writes.iter().map(|(name, _)| name.clone()).collect()
    };
    assert_eq!(writes(&cloud), [OLD_FILE_NAME, CLOUD_FILE_NAME]);
    let old = cloud.store.read(DRIVE, OLD_FILE_NAME).await.unwrap();
    let file: Value = serde_json::from_slice(&old[0].bytes).unwrap();
    // What 1.4.3 checks before it reads the format.
    assert_eq!((&file["format"], &file["formatVersion"]), (&json!("IsctCompanion"), &json!(3)));
    assert_eq!((&file["revision"], &file["updatedBy"]), (&json!(1), &json!("Laptop")));
    chrono::DateTime::parse_from_rfc3339(file["updatedAt"].as_str().unwrap()).unwrap();
    assert_eq!(file["document"]["schemaVersion"], 11);
    // Interrupted before the document was written, it is an empty cloud.
    cloud
        .store
        .stored
        .lock()
        .unwrap()
        .retain(|(name, _)| name == OLD_FILE_NAME);
    let mut again = cloud
        .push(DRIVE, document_with("local"), "laptop")
        .await
        .unwrap();
    assert_eq!(events(&mut again), ["local"]);
    assert_eq!(writes(&cloud), [OLD_FILE_NAME, CLOUD_FILE_NAME, CLOUD_FILE_NAME]);
}

/// Another device writes between the read and the write, which must take its
/// edits in rather than replace them.
#[tokio::test]
async fn a_conflict_merges_the_new_copy_before_writing_again() {
    let store = Objects::default();
    store.put(CLOUD_FILE_NAME, document_with("first").save(), "a");
    *store.racing.lock().unwrap() = Some(document_with("raced"));
    let cloud = cloud(store);
    let mut merged = cloud
        .push(DRIVE, document_with("local"), "laptop")
        .await
        .unwrap();
    assert_eq!(events(&mut merged), ["local", "raced"]);
    let written = [(CLOUD_FILE_NAME.to_owned(), vec!["raced".to_owned()])];
    assert_eq!(*cloud.store.writes.lock().unwrap(), written);
}

/// Several old files are read together, and the first one is closed: an older
/// version stops at any it cannot read. None of them goes.
#[tokio::test]
async fn old_files_stay_and_one_of_them_stops_older_versions() {
    let old = |title: &str| {
        let mut tables = serde_json::Map::new();
        for table in app_rules::workspace::backup::USER_BACKUP_TABLES {
            tables.insert((*table).into(), json!([]));
        }
        tables.insert("settings".into(), json!([]));
        tables["personal_events"] = json!([{"id":title,"rev":1,"title":title,
            "updatedAt":"2026-01-01T00:00:00Z","updatedBy":"phone"}]);
        let mut document = app_rules::workspace::backup::backup_document(
            json!("2026-01-01T00:00:00Z"),
            Value::Object(tables),
        );
        document["schemaVersion"] = json!(10);
        serde_json::to_vec(&json!({"format":"IsctCompanion","formatVersion":3,"revision":1,
            "document":document}))
        .unwrap()
    };
    let store = Objects::default();
    store.put(OLD_FILE_NAME, old("phone"), "a");
    store.put(OLD_FILE_NAME, old("tablet"), "b");
    let cloud = cloud(store);
    let mut merged = cloud
        .push(DRIVE, document_with("local"), "laptop")
        .await
        .unwrap();
    assert_eq!(events(&mut merged), ["local", "phone", "tablet"]);
    assert_eq!(
        *cloud.store.writes.lock().unwrap(),
        [
            (OLD_FILE_NAME.to_owned(), vec!["a".to_owned()]),
            (CLOUD_FILE_NAME.to_owned(), vec![]),
        ]
    );
    assert_eq!(cloud.store.tags(OLD_FILE_NAME), ["b", "tag-1"]);
}

#[tokio::test]
async fn an_unsupported_document_never_replaces_either_cloud_file() {
    use automerge::{transaction::Transactable, ROOT};
    for local_is_newer in [false, true] {
        let mut local = document_with("laptop");
        let mut remote = document_with("phone");
        let newer = if local_is_newer {
            &mut local
        } else {
            &mut remote
        };
        newer.put(ROOT, "format", "999").unwrap();
        newer.commit();
        let store = Objects::default();
        store.put(CLOUD_FILE_NAME, remote.save(), "original");
        let cloud = cloud(store);
        assert!(cloud.push(DRIVE, local, "laptop").await.is_err());
        assert_eq!(cloud.store.tags(CLOUD_FILE_NAME), ["original"]);
        assert!(cloud.store.writes.lock().unwrap().is_empty());
    }
}
