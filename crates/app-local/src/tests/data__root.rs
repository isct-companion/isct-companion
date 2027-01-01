use super::*;
use crate::store::DataStore;
use serde_json::json;
use std::fs;

fn scratch(name: &str) -> PathBuf {
    crate::test_support::made_folder(&format!("isct-root-{name}"))
}

fn event() -> serde_json::Value {
    json!({"title":"Study group","kind":"event","termId":"2026-3Q","room":"","days":[1],"startTime":"10:00","endTime":"11:00"})
}

/// One Core per data folder: a second one (a dev build beside the app) is
/// refused before it opens a database, and gets the folder once the first
/// lets go, as after a crash.
#[test]
fn a_second_core_is_refused_until_the_first_lets_go() {
    let directory = scratch("lock");
    let (store, created) = DataStore::initialize_dir(directory.clone()).unwrap();
    assert!(created);
    store.put_user_record("personal_events", event()).unwrap();
    assert!(matches!(
        DataStore::initialize_dir(directory.clone()),
        Err(DataError::Open(StoreOpenError::DirectoryInUse))
    ));
    drop(store);
    let (store, created) = DataStore::initialize_dir(directory.clone()).unwrap();
    assert!(!created, "the active generations are used as they are");
    assert_eq!(store.user_rows("personal_events").unwrap().len(), 1);
    drop(store);
}

/// The upgrade before 1.4.0 retired the flat files of the release before
/// generations (an index 1.4.0 wrote can still name them): maintenance deletes
/// them after the grace period, and leaves the ledger's generations, which
/// share `submissions/` with the flat snapshot blobs.
#[test]
fn retired_flat_files_go_after_the_grace_period_and_ledger_generations_stay() {
    let directory = scratch("flat");
    let (store, _) = DataStore::initialize_dir(directory.clone()).unwrap();
    for file in ["user.db", "cache.db"] {
        fs::write(directory.join(file), b"retired").unwrap();
    }
    fs::create_dir_all(directory.join(LEGACY_BLOBS)).unwrap();
    fs::write(directory.join(LEGACY_BLOBS).join("0a1b2c"), b"old blob").unwrap();
    let ledger = store
        .paths()
        .generation(StoreKind::Submissions, "generation");
    fs::create_dir_all(&ledger).unwrap();
    fs::write(ledger.join("submissions.db"), b"in use").unwrap();
    let now = app_infra::clock::now();
    store
        .root()
        .index()
        .execute(
            "INSERT INTO retired_store (kind, generation, retired_at) VALUES (?1, 'flat', ?2)",
            params![LEGACY_KIND, now.timestamp()],
        )
        .unwrap();
    assert_eq!(store.root().collect_retired(now).unwrap(), 0);
    assert!(directory.join("user.db").is_file(), "kept during the grace period");
    assert_eq!(
        store
            .root()
            .collect_retired(now + RETIRED_GRACE + chrono::Duration::days(1))
            .unwrap(),
        1
    );
    assert!(!directory.join("user.db").exists());
    assert!(!directory.join("cache.db").exists());
    assert!(!directory.join(LEGACY_BLOBS).join("0a1b2c").exists());
    assert!(ledger.join("submissions.db").is_file(), "a ledger generation is never legacy");
    drop(store);
}

/// School tables of an older format of this build are upgraded in place
/// (`migrations::upgrade_school`): 1.4.0's 1/2 (no change times or due marks
/// in `dataset_state`, no announcements), main's 3/4 (whose `dataset_state`
/// lacked both newer columns) 5/6 and later ones. The rows stay, 教務's offerings among
/// them, the sync records of
/// 教務's course search go, and below 9/10 every other key falls due so the
/// first sync reads it again. Those of a newer format are not read: they are emptied in
/// one transaction (with no freshness, which would call the lost rows fresh),
/// every user row stays, and the file stays where it is. Another user format,
/// or a file that is not a database, is refused with the file as it was:
/// nothing in it may be fetched again.
#[test]
fn school_tables_of_another_format_are_emptied_and_the_rest_refused() {
    let directory = scratch("school-format");
    let (store, _) = DataStore::initialize_dir(directory.clone()).unwrap();
    store.put_user_record("personal_events", event()).unwrap();
    let path = store.paths().store_db();
    drop(store);
    let set_version = |user: i64, school: i64| {
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(&format!(
                "INSERT OR REPLACE INTO dataset_state(dataset,key) VALUES('kyomu.page','grades');
                 PRAGMA user_version={};",
                migrations::store_version(user, school)
            ))
            .unwrap();
    };
    // The rows of formats before 19/20 were JSON.
    let json_rows = r#"
        DROP TABLE lms_courses;
        CREATE TABLE lms_courses (
          id TEXT PRIMARY KEY, value TEXT NOT NULL, hash TEXT NOT NULL,
          updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, rev INTEGER NOT NULL,
          source TEXT, deleted_at TEXT, last_seen_at TEXT, missing_since TEXT,
          lms_id INTEGER GENERATED ALWAYS AS (json_extract(value,'$.lmsId')) VIRTUAL
        );
        CREATE INDEX lms_courses_by_lms_id ON lms_courses(lms_id);
        INSERT INTO lms_courses(id,value,hash,updated_at,updated_by,rev)
          VALUES('lms-course:42','{"id":"lms-course:42","lmsId":42,"offeringId":null,
            "shortname":"CSC.T273[2026]","title":{"en":"Compilers"},"year":2026,"quarters":["3Q"],
            "url":"https://lms.s.isct.ac.jp/2025/course/view.php?id=42","hidden":false,
            "timetables":{},"sections":[],"rev":1,"updatedAt":"2026-10-01T00:00:00Z",
            "updatedBy":"lms"}','hash','2026-10-01T00:00:00Z','lms',1);
        DROP TABLE offerings;
        CREATE TABLE offerings (
          id TEXT PRIMARY KEY, value TEXT NOT NULL, hash TEXT NOT NULL,
          updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, rev INTEGER NOT NULL,
          source TEXT, deleted_at TEXT, last_seen_at TEXT, missing_since TEXT,
          year INTEGER GENERATED ALWAYS AS (json_extract(value,'$.year')) VIRTUAL
        );
        CREATE INDEX offerings_by_year ON offerings(year);
        INSERT INTO offerings(id,value,hash,updated_at,updated_by,rev)
          VALUES('202501234','{"id":"202501234","year":2025,"quarters":["1Q"],"code":"PHY.Q206",
            "title":{"ja":"量子力学"},"instructors":[{"ja":"佐藤"}],
            "credits":{"lecture":2,"exercise":0,"lab":0},"instructionLanguage":"ja",
            "format":{"kinds":["lecture"]},"intensive":false,"syllabusUrl":"https://example.org",
            "schedule":[{"kind":"weekly","day":1,"periods":[3,4],"room":{"ja":""}},
              {"kind":"on-demand","room":{"ja":""}}],
            "kyomu":{"group":"A","mark":"required","category":"","prerequisite":false,
              "fetchedAt":"2025-04-01"},
            "sourceKey":"kyomu:2025:offering:PHY.Q206","rev":1,
            "updatedAt":"2025-10-01T00:00:00Z","updatedBy":"catalog",
            "lastSeenAt":"2025-10-01T00:00:00Z"}','h','2025-10-01T00:00:00Z','catalog',1);
    "#;
    let count = |sql: &str| -> i64 {
        rusqlite::Connection::open(&path)
            .unwrap()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    };
    let (user, school) = (migrations::USER_SCHEMA_VERSION, migrations::SCHOOL_SCHEMA_VERSION);

    for written in (1..school - 1).step_by(2) {
        // A build with the map numbers each format one higher.
        let from = written + 1 - school % 2;
        let older = match written {
            1 => {
                "ALTER TABLE dataset_state DROP COLUMN changed_at;
                 ALTER TABLE dataset_state DROP COLUMN due_marks;
                 DROP TABLE announcements;"
            }
            3 => {
                "ALTER TABLE dataset_state DROP COLUMN changed_at;
                 ALTER TABLE dataset_state DROP COLUMN due_marks;"
            }
            _ => "",
        };
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(&format!(
                "DROP TABLE subjects; DROP TABLE subject_codes; DROP TABLE catalog_files;
                 DROP TABLE room_table; DROP TABLE syllabus_files; {older} {json_rows}
                 CREATE TABLE timetable_courses(id TEXT PRIMARY KEY);
                 CREATE TABLE memberships(id TEXT PRIMARY KEY);
                 INSERT INTO dataset_state(dataset,key,fetched_at)
                   VALUES('catalog.official','2025/PHY','2025-10-01T00:00:00Z');
                 INSERT INTO sync_runs(run,dataset,key,started_at,finished_at,outcome)
                   VALUES('r','catalog.official','2025/PHY','2025-10-01T00:00:00Z',
                          '2025-10-01T00:00:01Z','complete');
                 INSERT OR REPLACE INTO dataset_state(dataset,key,validator)
                   VALUES('reference','courses/2026','v'),('reference','exams/2026','v');"
            ))
            .unwrap();
        set_version(user, from);
        if written == 1 {
            let database = rusqlite::Connection::open(&path).unwrap();
            database
                .execute_batch(
                    "CREATE TRIGGER fail_due BEFORE UPDATE ON dataset_state
                 BEGIN SELECT RAISE(FAIL,'migration interrupted'); END;",
                )
                .unwrap();
            assert!(DataStore::initialize_dir(directory.clone()).is_err());
            assert_eq!(file_version(&path).unwrap(), migrations::store_version(user, from));
            assert_eq!(count("SELECT count(*) FROM sqlite_master WHERE name='subjects'"), 0);
            assert_eq!(
                count("SELECT count(*) FROM dataset_state WHERE dataset='catalog.official'"),
                1
            );
            database.execute_batch("DROP TRIGGER fail_due").unwrap();
        }
        let (store, changed) = DataStore::initialize_dir(directory.clone()).unwrap();
        assert!(!changed, "format {from}");
        assert_eq!(store.table_rows("lms_courses").unwrap().len(), 1);
        // 教務's offerings stay until Isct-Data's file of their year replaces them.
        assert!(store.catalog_offering("202501234").unwrap().is_some());
        // From 9/10 on the stored rows are the same, so only the catalog is
        // read again, and whole: below 17/18 its offerings do not say yet
        // whether their syllabus is written.
        let mut states: Vec<_> = store
            .freshness(None)
            .unwrap()
            .into_iter()
            .map(|state| (state.key, state.validator, state.due_marks.is_empty()))
            .collect();
        states.sort();
        let same = written >= 9;
        let whole = written >= 17;
        assert_eq!(
            states,
            [
                ("courses/2026".into(), whole.then(|| "v".into()), whole),
                ("exams/2026".into(), Some("v".into()), same),
                ("grades".into(), None, same),
            ],
            "format {from}"
        );
        let (runs, added, unwritten): (i64, i64, i64) = rusqlite::Connection::open(&path)
            .unwrap()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM sync_runs), (SELECT COUNT(*) FROM subjects)
                          + (SELECT COUNT(*) FROM room_table)
                          + (SELECT COUNT(*) FROM syllabus_files),
                        (SELECT COUNT(*) FROM sqlite_master
                         WHERE name IN ('timetable_courses','memberships'))",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!((runs, added, unwritten), (0, 0, 0), "format {from}");
        drop(store);
    }

    set_version(user, school + 2);
    let (store, changed) = DataStore::initialize_dir(directory.clone()).unwrap();
    assert!(changed);
    assert_eq!(store.paths().store_db(), path);
    assert!(store.table_rows("lms_courses").unwrap().is_empty());
    assert!(store.freshness(None).unwrap().is_empty());
    assert_eq!(store.user_rows("personal_events").unwrap().len(), 1);
    drop(store);
    let (store, changed) = DataStore::initialize_dir(directory.clone()).unwrap();
    assert!(!changed, "the format is current now");
    drop(store);

    // A store of user format 3 gains the session records in place and keeps
    // the person's rows (slotledger `7crxyp`).
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("DROP TABLE session_records;")
        .unwrap();
    set_version(user - 1, school);
    let (store, _) = DataStore::initialize_dir(directory.clone()).unwrap();
    assert_eq!(store.paths().store_db(), path);
    assert!(store.user_rows("session_records").unwrap().is_empty());
    assert_eq!(store.user_rows("personal_events").unwrap().len(), 1);
    drop(store);
    assert_eq!(count("PRAGMA user_version"), migrations::store_version(user, school));

    set_version(user + 1, school);
    assert!(matches!(
        DataStore::initialize_dir(directory.clone()),
        Err(DataError::Open(StoreOpenError::UnsupportedFormat {
            store: StoreKind::Store,
            ..
        }))
    ));
    assert_eq!(
        count("SELECT count(*) FROM personal_events"),
        1,
        "a refused store is left as it was"
    );

    fs::write(&path, b"not a database").unwrap();
    assert!(DataStore::initialize_dir(directory.clone()).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"not a database");
}
