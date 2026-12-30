//! Store, real published data and file fixtures shared with dependent crates.
#![allow(clippy::unwrap_used, clippy::panic)]
use crate::{
    ingest::subscriptions::{CourseFile, ExamFeedKind, PublishedExamFeed},
    store::DataStore,
};
pub use app_infra::files::test_support::{folder, made_folder};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use crate::store::{sync_state, DataError, WorkspaceChangeSource};
use app_rules::freshness::{Key, KeyState, Outcome};

/// Seeds a school row as a read stores it, or a person's record as an older
/// version's copy brings it: converted, under the id every device gives it.
pub fn seed_row(
    tx: &rusqlite::Transaction<'_>,
    table: &str,
    value: &Value,
) -> Result<(), DataError> {
    let mut row = school_record(table, value);
    if !app_rules::workspace::backup::USER_BACKUP_TABLES.contains(&table) {
        return crate::store::upsert_row(tx, table, &row, true).map(|_| ());
    }
    crate::store::course_keys::to_synced(tx, table, &mut row)?;
    let mut copy = app_rules::merge::old_copy::convert(&json!({"tables": {table: [row]}}))?;
    let mut doc = crate::store::user_document::load(tx)?;
    crate::store::user_document::merge(tx, &mut doc, &mut copy)
}

/// `fields` with every field a row of `table` cannot do without: a row that
/// lacks one cannot be stored.
fn school_record(table: &str, fields: &Value) -> Value {
    let mut row = match table {
        "grades" => json!({"category":{"ja":"専門科目"},"title":"Physics"}),
        "gpa_by_term" => json!({"cells":[]}),
        "registrations" => json!({"offeringId":"202602440"}),
        "lms_items" => json!({"kind":"material","courseId":"","session":0,"title":"","type":"link",
            "source":{"provider":"lms"}}),
        "assignments" => json!({"kind":"assignment","courseId":"","title":"","details":"",
            "source":{"provider":"lms"}}),
        "lms_courses" => {
            json!({"lmsId":42,"shortname":"","title":{},"quarters":[],"url":""})
        }
        "offerings" => json!({"year":2026,"quarters":["3Q"],"code":"MTH.A201","title":{},
            "instructors":[],"instructionLanguage":"ja","format":{"kinds":[]},
            "credits":{"lecture":2,"exercise":0,"lab":0},"schedule":[],"intensive":false,
            "syllabusUrl":""}),
        "academic_calendar" => {
            json!({"date":"2026-10-13","type":"holiday","label":{"ja":"休日"}})
        }
        _ => json!({}),
    };
    let row_fields = row.as_object_mut().unwrap();
    row_fields.insert("rev".into(), 1.into());
    row_fields.insert("updatedAt".into(), "2026-10-01T00:00:00Z".into());
    row_fields.insert("updatedBy".into(), "school".into());
    row_fields.extend(fields.as_object().unwrap().clone());
    row
}

/// Makes `store`'s file one of the version before the document (user format
/// 4), whose user rows are what it holds: opening it again upgrades it.
pub fn without_document(store: &DataStore) {
    let connection = store.test_connection();
    with_json_rows(store);
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    connection
        .execute_batch(
            "DROP TABLE user_changes; DROP TABLE user_direct_tables; DROP TABLE user_document;",
        )
        .unwrap();
    connection
        .pragma_update(None, "user_version", 4000 + version % 1000)
        .unwrap();
}

/// Gives every user table the form user format 6 and older had: the whole row as
/// JSON in `value`.
pub fn with_json_rows(store: &DataStore) {
    let connection = store.test_connection();
    connection
        .execute_batch("DROP TABLE IF EXISTS user_hidden_revisions;")
        .unwrap();
    for table in app_rules::workspace::backup::USER_BACKUP_TABLES {
        let columns = "SELECT count(*) FROM pragma_table_info(?1) WHERE name='value'";
        let json: bool = connection
            .query_row(columns, [table], |row| row.get(0))
            .unwrap();
        if json {
            continue;
        }
        let rows = store.user_rows(table).unwrap();
        connection
            .execute_batch(&format!(
                "DROP TABLE {table};
                 CREATE TABLE {table} (
                   id TEXT PRIMARY KEY, value TEXT NOT NULL, hash TEXT NOT NULL,
                   updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, rev INTEGER NOT NULL,
                   source TEXT, deleted_at TEXT
                 );"
            ))
            .unwrap();
        for row in rows {
            connection
                .execute(
                    &format!("INSERT INTO {table} VALUES (?1,?2,'h',?3,?4,?5,NULL,?6)"),
                    rusqlite::params![
                        row["id"].as_str(),
                        row.to_string(),
                        row["updatedAt"].as_str(),
                        row["updatedBy"].as_str(),
                        row["rev"].as_i64(),
                        row["deletedAt"].as_str(),
                    ],
                )
                .unwrap();
        }
    }
}

pub fn seed(store: &DataStore, table: &str, value: &Value) {
    store.write(None, |tx| seed_row(tx, table, value)).unwrap();
}

pub fn row<'a>(rows: &'a [Value], id: &str) -> &'a Value {
    rows.iter()
        .find(|row| row["id"] == id)
        .unwrap_or_else(|| panic!("missing row {id}"))
}

pub fn manual_course(id: &str, term: &str, extra: Value) -> Value {
    let mut row = json!({"id":id,"termId":term,"source":{"provider":"manual"}});
    row.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    app_rules::test_support::course(row)
}

pub fn save_at(store: &DataStore, table: &str, row: Value, rev: u64) -> Result<Value, DataError> {
    store.put_user_record_checked(table, row, WorkspaceChangeSource::UserIntent, Some(rev))
}

pub fn completed(
    conn: &rusqlite::Connection,
    key: &Key,
    validator: Option<&str>,
    at: chrono::DateTime<chrono::Utc>,
) -> Result<(), DataError> {
    sync_state::commit(
        conn,
        key,
        sync_state::Commit {
            validator,
            outcome: Outcome::Complete,
            message: None,
        },
        at,
    )
}

pub fn key_state(store: &DataStore, key: &Key) -> Option<KeyState> {
    sync_state::get(&store.test_connection(), key).unwrap()
}

/// An empty data store in a folder of its own.
pub fn data(name: &str) -> DataStore {
    DataStore::initialize_dir(folder(name)).unwrap().0
}

/// One file of Isct-Data as it publishes it, by its path in that
/// repository (`subjects/v1/subjects.json`). The files are not in this
/// repository: `ISCT_DATA_DIR` names a folder laid out like Isct-Data, the
/// pinned files the `isct-data` workflow fetches, so the tests that read it
/// carry `isct_data` in their names and run only with `--ignored`.
pub fn isct_data(path: &str) -> String {
    let root = std::env::var("ISCT_DATA_DIR").unwrap_or_else(|_| {
        panic!("ISCT_DATA_DIR must name a folder laid out like Isct-Data, holding {path}")
    });
    std::fs::read_to_string(std::path::Path::new(&root).join(path))
        .unwrap_or_else(|error| panic!("cannot read {path} in ISCT_DATA_DIR ({root}): {error}"))
}

pub fn offering(raw: &str, id: &str) -> Value {
    let file: CourseFile = serde_json::from_str(raw).unwrap();
    file.offerings
        .iter()
        .find(|o| o.id == id)
        .unwrap()
        .row(2026, &file.group.id)
}

pub fn science(id: &str) -> Value {
    offering(
        include_str!("../../../app-core/tests/fixtures/subscriptions/data/2026/courses.json"),
        id,
    )
}

pub fn exams(raw: &str) -> PublishedExamFeed {
    PublishedExamFeed {
        kind: ExamFeedKind::Exams,
        level: "undergraduate".into(),
        quarter: "3q".into(),
        url: "https://raw.githubusercontent.com/isct-companion/Isct-Data/main/exam/undergraduate/2026-3q.json".into(),
        feed: serde_json::from_str(raw).unwrap(),
    }
}

pub fn archive(path: &Path, files: &[(&str, &str)]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, body) in files {
        if name.ends_with('/') {
            zip.add_directory(*name, options).unwrap();
            continue;
        }
        zip.start_file(*name, options).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

pub fn store(name: &str) -> DataStore {
    crate::test_support::data(&format!("course-materials-{name}"))
}

pub fn root(name: &str) -> PathBuf {
    crate::test_support::folder(&format!("course-materials-{name}"))
}

/// A course as LMS enrolment writes it: its id and the folder Core names.
pub fn enrolled(store: &DataStore) -> (String, app_rules::views::course_detail::CourseKey) {
    let enrolment: app_rules::school::lms::LmsEnrolment = serde_json::from_value(json!({
        "language":"en",
        "courses":[{"id":99,"idnumber":"202602431","shortname":"CSC.T273[2026]","fullname":"Compilers","coursecategory":3}],
        "timetables":[{"term":"2026-3Q","meetings":{"99":[{"day":2,"periods":[3,4]}]},"unscheduled":[]}]
    }))
    .unwrap();
    store
        .write(Some(crate::store::WorkspaceChangeSource::SchoolPull), |transaction| {
            crate::ingest::lms::apply_lms_enrolment(
                transaction,
                &enrolment,
                app_infra::clock::now(),
            )
            .map_err(|error| crate::store::DataError::from(error.to_string()))
        })
        .unwrap();
    let workspace = store.load_fields(&["courses"]).unwrap();
    let row = &workspace["courses"][0];
    (
        row["id"].as_str().unwrap().to_owned(),
        app_rules::views::course_detail::files_of(&app_rules::workspace::rows::read(row).unwrap()),
    )
}

#[cfg(feature = "desktop-workspaces")]
pub mod workspace {
    use super::*;
    use crate::files::workspaces::{WorkspaceInfo, Workspaces};
    use app_rules::views::course_detail::CourseKey;
    pub struct Fixture(pub PathBuf);
    impl Fixture {
        pub fn new(name: &str) -> Self {
            let path = crate::test_support::made_folder(&format!("core-workspace-{name}"));
            Self(path)
        }
    }

    pub fn course() -> CourseKey {
        CourseKey {
            term: "2026-3Q".into(),
            course: "CSC.T251".into(),
        }
    }

    /// A workspace of `assignment`, without a brief or handouts.
    pub fn created(service: &Workspaces, assignment: &str) -> WorkspaceInfo {
        service
            .create(&course(), assignment.into(), "Report".into(), String::new(), Vec::new())
            .unwrap()
    }
}

/// `to` receives what `from` holds, as a sync brings it.
pub fn sync(from: &DataStore, to: &DataStore) {
    to.merge_document(&mut from.user_document().unwrap(), WorkspaceChangeSource::CloudSync)
        .unwrap();
}

/// A readable copy, as versions before the document synced it, reaching
/// `store`: a document of its own, merged.
pub fn receive_old_copy(store: &DataStore, copy: &Value) -> Result<(), DataError> {
    let mut converted = app_rules::merge::old_copy::convert(copy)?;
    store.merge_document(&mut converted, WorkspaceChangeSource::CloudSync)
}

pub mod backup {
    use super::*;
    use crate::backup::BackupService;
    pub struct Fixture {
        pub root: PathBuf,
        pub backup: BackupService,
        pub store: DataStore,
    }
    impl Default for Fixture {
        fn default() -> Self {
            let root = crate::test_support::made_folder("core-backup");
            let store = DataStore::initialize_dir(root.clone()).unwrap().0;
            let backup = BackupService::new(store.clone());
            Self { root, backup, store }
        }
    }
    impl Fixture {
        pub fn add_event(&self, title: &str) -> String {
            let saved = self.store.put_user_record("personal_events", json!({"title": title, "kind": "event", "termId": "2026-3Q", "room": "", "days": [1], "startTime": "10:00", "endTime": "11:00"})).unwrap();
            saved["id"].as_str().unwrap().to_owned()
        }
        /// A copy of an older version arriving from another device.
        pub fn sync_in(&self, document: &Value) {
            super::receive_old_copy(&self.store, document).unwrap();
        }
        /// Titles of the events that are not deleted.
        pub fn events(&self) -> Vec<String> {
            let mut titles = self
                .store
                .user_rows("personal_events")
                .unwrap()
                .into_iter()
                .filter(|row| row["deletedAt"].is_null())
                .map(|row| row["title"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>();
            titles.sort();
            titles
        }
    }
}
