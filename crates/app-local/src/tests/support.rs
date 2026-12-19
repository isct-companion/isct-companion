//! Store, real published data and file fixtures shared with dependent crates.
#![allow(clippy::unwrap_used, clippy::panic)]
use crate::{
    ingest::subscriptions::{CourseFile, ExamFeedKind, PublishedExamFeed},
    store::DataStore,
};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};
/// A path for `name` that no other test has. Nothing is there yet.
///
/// A run's folders are together and the next run an hour later removes them:
/// a `tempfile::TempDir` would have to outlive every store opened inside it,
/// and tests that kept no guard left theirs behind for good.
pub fn folder(name: &str) -> PathBuf {
    static RUN: LazyLock<PathBuf> = LazyLock::new(|| {
        let runs = std::env::temp_dir().join("isct-core-tests");
        for run in fs::read_dir(&runs).into_iter().flatten().flatten() {
            let age = run.metadata().and_then(|entry| entry.modified()).ok();
            if age.and_then(|at| at.elapsed().ok()) > Some(Duration::from_secs(3600)) {
                let _ = fs::remove_dir_all(run.path());
            }
        }
        let run = runs.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&run).unwrap();
        run
    });
    RUN.join(format!("{name}-{}", uuid::Uuid::new_v4()))
}

/// `folder`, made.
pub fn made_folder(name: &str) -> PathBuf {
    let path = folder(name);
    fs::create_dir_all(&path).unwrap();
    path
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
        .write(
            Some(crate::store::WorkspaceChangeSource::SchoolPull),
            |transaction| {
                crate::ingest::lms::apply_lms_enrolment(
                    transaction,
                    &enrolment,
                    app_infra::clock::now(),
                )
                .map_err(|error| crate::store::DataError::from(error.to_string()))
            },
        )
        .unwrap();
    let workspace = store.load_fields(&["courses"]).unwrap();
    let row = &workspace["courses"][0];
    (
        row["id"].as_str().unwrap().to_owned(),
        app_rules::views::course_detail::files_of(row).unwrap(),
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
            .create(
                &course(),
                assignment.into(),
                "Report".into(),
                String::new(),
                Vec::new(),
            )
            .unwrap()
    }
}

pub mod backup {
    use super::*;
    use crate::{backup::BackupService, store::WorkspaceChangeSource};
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
            Self {
                root,
                backup,
                store,
            }
        }
    }
    impl Fixture {
        pub fn add_event(&self, title: &str) -> String {
            let saved = self.store.put_user_record("personal_events", json!({"title": title, "kind": "event", "termId": "2026-3Q", "room": "", "days": [1], "startTime": "10:00", "endTime": "11:00"})).unwrap();
            saved["id"].as_str().unwrap().to_owned()
        }
        /// A copy arriving from another device.
        pub fn sync_in(&self, document: &Value) {
            self.backup
                .apply(document, WorkspaceChangeSource::CloudSync)
                .unwrap();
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

/// Inserts a row as a school read stores it.
pub fn school_row(table: &str, id: &str, value: &str) -> String {
    format!(
        "INSERT INTO {table}(id,value,hash,updated_at,updated_by,rev)
           VALUES('{id}','{value}','hash','2026-10-01T00:00:00Z','kyomu',1);"
    )
}
