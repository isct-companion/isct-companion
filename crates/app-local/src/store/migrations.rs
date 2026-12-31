//! The schema of the store's one database file. A generation starts at the
//! current schema (`store::root`). Known older user formats upgrade in place.
//!
//! Three groups of tables share the file, so a transaction that writes several
//! is one commit and a read sees one state of all of them. The user tables hold
//! what the person made or chose: the only tables backup and cloud sync read.
//! The cache tables hold every school and reference record and the catalog with
//! its search index. The sync tables hold the sync engine's bookkeeping about
//! those records: freshness and run records. Everything in the last two is
//! fetched again when it is lost, so tables of another school format are not
//! read: they are dropped and created empty
//! (`approach/store-generation-publication`).
use super::record::upsert;
use super::school_tables::{SchoolTable, SCHOOL_TABLES};
use super::{course_rooms, tables, user_document, DataError};
use app_rules::freshness::{Dataset, Key};
use app_rules::workspace::backup::USER_BACKUP_TABLES;
use app_rules::workspace::contracts::ScheduledTask;
use rusqlite::{Connection, Transaction};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

pub(super) const STORE_FILE: &str = "store.db";
/// The user tables' format (slotledger `7crxyp`). Version 4 adds
/// `session_records`, the person's class-session changes as records. Version 5
/// adds `user_document`, which the other user tables are generated from
/// (`approach/cloud-record-merge`). Version 6 appends changes between checkpoints.
/// Version 7 gives `personal_events` and `course_overrides` a column per field
/// (`store::user_tables`). Version 8 remembers the last local revision of a
/// record while this version cannot show it. Version 9 gives the other tables
/// the document generates a column per field, and version 10 `scheduled_tasks`.
pub(crate) const USER_SCHEMA_VERSION: i64 = 10;
/// The oldest user format `upgrade_user` brings forward.
const OLDEST_USER_SCHEMA: i64 = 3;
/// The school tables' format. A build with the campus map (iOS, Android) has one
/// table more, `campus_map`, so its format is one more; every other build
/// never creates that table. A store belongs to one build, and a store of
/// another format has its cache rebuilt like any format change, except an
/// older format of the same build, which `upgrade_school` brings forward in
/// place. A change to the school tables raises both by two, so one build's
/// format is never one the other build used.
/// Versions 5/6 include announcements and the change timestamps and due marks
/// in `dataset_state`. Versions 3/4 were used by both sets of changes.
/// Versions 7/8: the catalog is Isct-Data's (`catalog_files`), with the
/// subject registry (`subjects`, `subject_codes`).
/// Versions 9/10 store forum posts separately from the module introduction.
/// Versions 11/12 drop `timetable_courses` and `memberships`, which nothing
/// wrote (a course and its memberships are merged ones), and add
/// `room_changes`.
/// Versions 13/14 add `room_table`.
/// Versions 15/16 add `syllabus_files`.
/// Versions 17/18 store with each offering whether its syllabus is written.
/// Versions 19/20 give the records a column per field
/// (`store::school_tables`).
#[cfg(not(feature = "campus-map"))]
pub(crate) const SCHOOL_SCHEMA_VERSION: i64 = 19;
#[cfg(feature = "campus-map")]
pub(crate) const SCHOOL_SCHEMA_VERSION: i64 = 20;
/// From this format on, only the course catalog is read again by an upgrade.
const SAME_ROWS_FROM: i64 = 9;
/// From this format on, a stored offering says whether its syllabus is written.
const SYLLABUS_WRITTEN_FROM: i64 = 17;
pub(super) const STORE_VERSION: i64 = store_version(USER_SCHEMA_VERSION, SCHOOL_SCHEMA_VERSION);

/// `PRAGMA user_version` of a store: its user and school formats, which change
/// apart and are dealt with apart, in one number that commits with the tables.
pub(super) const fn store_version(user: i64, school: i64) -> i64 {
    user * 1000 + school
}

/// The user and school formats `store_version` holds.
pub(super) const fn store_formats(version: i64) -> (i64, i64) {
    (version / 1000, version % 1000)
}

/// The user tables (`docs/data-ownership.md`): records the person made,
/// settings, and `course_keys`, which pins the internal course ids plans,
/// plan items and overrides refer to; rebuilding it from a later sync that
/// has not seen an offering id yet would give the same course another id.
pub(crate) const USER_TABLES: &[&str] = &[
    "manual_courses",
    "course_keys",
    "manual_memberships",
    "course_overrides",
    "plan_items",
    "personal_events",
    "calendar_exceptions",
    "assignment_marks",
    "settings",
    "intensive_schedules",
    "subscriptions",
    "schedule_overrides",
    "scheduled_tasks",
    "session_records",
    "user_document",
    "user_changes",
    "user_direct_tables",
    "user_hidden_revisions",
    "unread_records",
];

/// The cache tables: school and reference records, the catalog and its
/// index.
pub(crate) const CACHE_TABLES: &[&str] = &[
    "assignments",
    "offerings",
    "offerings_fts",
    "lms_courses",
    "lms_items",
    "registrations",
    "registration_states",
    "grades",
    "requirement_progress",
    "gpa_summary",
    "gpa_by_term",
    "academic_calendar",
    "departments",
    "recommended_courses",
    "important_dates",
    "exams",
    "class_schedules",
    "subjects",
    "subject_codes",
    "catalog_files",
    "room_changes",
    "room_table",
    "syllabus_files",
    "merged_courses",
    "merged_memberships",
    "merged_terms",
    "merge_state",
    #[cfg(feature = "campus-map")]
    "campus_map",
    "announcements",
];

/// Cache tables derived from the others (`store::course_merge`): a reset
/// does not count them as removed records.
pub(crate) const DERIVED_TABLES: &[&str] = &[
    "merged_courses",
    "merged_memberships",
    "merged_terms",
    "merge_state",
];

/// The sync tables: freshness per key and one row per read.
pub(crate) const SYNC_TABLES: &[&str] = &["dataset_state", "sync_runs"];

/// FTS5 virtual tables; SQLite keeps their rows in `<name>_*` shadow tables.
pub(super) const FTS_TABLES: &[&str] = &["offerings_fts"];

/// Every table of the store.
pub(super) fn all_tables() -> std::collections::BTreeSet<String> {
    USER_TABLES
        .iter()
        .chain(CACHE_TABLES)
        .chain(SYNC_TABLES)
        .map(|table| (*table).to_string())
        .collect()
}

pub(super) const USER_SCHEMA: &str = r#"
CREATE TABLE course_keys (
  key TEXT PRIMARY KEY, course_id TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE INDEX course_keys_by_course ON course_keys(course_id);
CREATE TABLE settings (
  key TEXT PRIMARY KEY, value TEXT NOT NULL, hash TEXT NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, rev INTEGER NOT NULL,
  source TEXT, deleted_at TEXT
);
"#;

/// The user tables with a column per field, each the fields of its struct
/// (`store::user_tables`). All but `scheduled_tasks` are generated from the
/// document, so an upgrade creates them anew.
const COLUMN_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS manual_courses (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, source_key TEXT, offering_id TEXT,
  names TEXT, lms_course_id INTEGER, code TEXT NOT NULL, title TEXT NOT NULL,
  instructor TEXT NOT NULL, credits REAL NOT NULL, credit_split TEXT NOT NULL,
  instruction_language TEXT NOT NULL, color TEXT NOT NULL, meetings TEXT NOT NULL,
  source TEXT NOT NULL, url TEXT, last_seen_at TEXT, missing_since TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS manual_memberships (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, course_id TEXT NOT NULL,
  status TEXT NOT NULL, evidence TEXT NOT NULL, source_key TEXT,
  last_seen_at TEXT, missing_since TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS plan_items (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, offering_id TEXT, course_id TEXT,
  state TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS personal_events (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, title TEXT NOT NULL, room TEXT NOT NULL,
  days TEXT NOT NULL, start_time TEXT NOT NULL, end_time TEXT NOT NULL, color TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS calendar_exceptions (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  date TEXT NOT NULL, exception_type TEXT NOT NULL, replacement_day INTEGER,
  label TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS assignment_marks (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source_key TEXT NOT NULL, assignment_id TEXT, hidden INTEGER NOT NULL,
  pinned INTEGER, completed_at TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS intensive_schedules (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  course_id TEXT NOT NULL, "from" TEXT NOT NULL, "to" TEXT NOT NULL,
  periods TEXT NOT NULL, days TEXT, room TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS subscriptions (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  url TEXT NOT NULL, kind TEXT NOT NULL, enabled INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS schedule_overrides (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  target_key TEXT NOT NULL, target_kind TEXT, course_id TEXT, date TEXT,
  periods TEXT, start_time TEXT, end_time TEXT, room TEXT, title TEXT,
  hidden INTEGER NOT NULL, mark TEXT, base TEXT, exam TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS session_records (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  course_id TEXT NOT NULL, target TEXT NOT NULL, nearby TEXT, presence TEXT, "when" TEXT,
  room TEXT, mark TEXT, title TEXT, exam TEXT, placed TEXT, history TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS course_overrides (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source_key TEXT NOT NULL, course_id TEXT, title TEXT, instructor TEXT, color TEXT,
  lesson_log TEXT, extra_classes TEXT, rooms TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS scheduled_tasks (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  name TEXT NOT NULL, action TEXT NOT NULL, hook_id TEXT, schedule TEXT NOT NULL,
  enabled INTEGER NOT NULL, last_occurrence_at TEXT, last_run_at TEXT, last_result TEXT
) STRICT;
"#;

/// The user tables formats after `OLDEST_USER_SCHEMA` added, which
/// `upgrade_user` adds to an older store: the document
/// (`store::user_document`), one row whose `stale` says that the tables
/// generated from it are behind, what is kept about it, and
/// `unread_records`: rows only this device had that an upgrade could not read,
/// as their JSON, so that nothing the person made is lost for good.
const ADDED_USER_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS user_document (
  id INTEGER PRIMARY KEY CHECK (id=1), data BLOB NOT NULL, stale INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS user_changes (
  seq INTEGER PRIMARY KEY, version TEXT NOT NULL, data BLOB NOT NULL, latest_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS user_direct_tables (name TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS user_hidden_revisions (
  table_name TEXT NOT NULL, id TEXT NOT NULL, rev INTEGER NOT NULL,
  PRIMARY KEY (table_name, id)
) STRICT;
CREATE TABLE IF NOT EXISTS unread_records (
  table_name TEXT NOT NULL, id TEXT NOT NULL, value TEXT NOT NULL,
  PRIMARY KEY (table_name, id)
) STRICT;
"#;

/// The school's records, each table the fields of its struct
/// (`store::school_tables`). `hash` is of what the last read of the row said.
const READ_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS lms_courses (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  lms_id INTEGER NOT NULL, offering_id TEXT, shortname TEXT NOT NULL, title TEXT NOT NULL,
  year INTEGER, quarters TEXT NOT NULL, url TEXT NOT NULL, hidden INTEGER NOT NULL,
  timetables TEXT NOT NULL, sections TEXT NOT NULL, hash TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS lms_courses_by_lms_id ON lms_courses(lms_id);
CREATE INDEX IF NOT EXISTS lms_courses_by_offering ON lms_courses(offering_id);
CREATE TABLE IF NOT EXISTS lms_items (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, course_id TEXT NOT NULL, session INTEGER NOT NULL, title TEXT NOT NULL,
  material_type TEXT NOT NULL, name TEXT, source_key TEXT, cmid INTEGER, lms_course_id INTEGER,
  section_id INTEGER, section_number INTEGER, section_title TEXT, module TEXT, visible INTEGER,
  url TEXT, modified INTEGER, new_at TEXT, source TEXT NOT NULL, last_seen_at TEXT,
  missing_since TEXT, hash TEXT NOT NULL, resource_url TEXT, folder_files TEXT,
  forum_posts TEXT, body_html TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS lms_items_by_cmid ON lms_items(cmid);
CREATE INDEX IF NOT EXISTS lms_items_by_lms_course ON lms_items(lms_course_id);
CREATE INDEX IF NOT EXISTS lms_items_by_url ON lms_items(url);
CREATE INDEX IF NOT EXISTS lms_items_by_resource_url ON lms_items(resource_url);
CREATE INDEX IF NOT EXISTS lms_items_by_course ON lms_items(course_id);
CREATE TABLE IF NOT EXISTS assignments (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, course_id TEXT NOT NULL, title TEXT NOT NULL, details TEXT NOT NULL,
  due_at TEXT, source_key TEXT, source_url TEXT, lms_cmid INTEGER, lms_course_id INTEGER,
  submission TEXT, grade TEXT, graded_at TEXT, state_read INTEGER, accepts_submission INTEGER,
  takes_files INTEGER, submission_status TEXT, source TEXT NOT NULL, last_seen_at TEXT,
  missing_since TEXT, hash TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS assignments_by_cmid ON assignments(lms_cmid);
CREATE INDEX IF NOT EXISTS assignments_by_lms_course ON assignments(lms_course_id);
CREATE INDEX IF NOT EXISTS assignments_by_course ON assignments(course_id);
CREATE TABLE IF NOT EXISTS offerings (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  year INTEGER NOT NULL, quarters TEXT NOT NULL, code TEXT NOT NULL, class TEXT,
  source_key TEXT, unit_code TEXT, units TEXT, title TEXT NOT NULL, instructors TEXT NOT NULL,
  instruction_language TEXT NOT NULL, format TEXT NOT NULL, credits TEXT NOT NULL,
  schedule TEXT NOT NULL, intensive INTEGER NOT NULL, syllabus_url TEXT NOT NULL,
  syllabus_written INTEGER, catalog_file TEXT, last_seen_at TEXT, missing_since TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS offerings_by_year ON offerings(year);
CREATE TABLE IF NOT EXISTS room_changes (
  offering_id TEXT PRIMARY KEY NOT NULL, changed_at TEXT NOT NULL, rooms TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS registrations (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  offering_id TEXT NOT NULL, kind TEXT, code TEXT, title TEXT, instructor TEXT,
  schedule TEXT, requirement TEXT, course_state TEXT, declared_only INTEGER,
  credits TEXT, unit TEXT, unit_total REAL, quarters TEXT, effective_credits REAL,
  inactive_quarters TEXT, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS registration_states (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  state TEXT NOT NULL, raw TEXT NOT NULL, saved_at TEXT, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS grades (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  category TEXT NOT NULL, title TEXT NOT NULL, code TEXT, instructor TEXT,
  recommended TEXT, credits TEXT, effective_credits REAL, result TEXT,
  quarter TEXT, completed TEXT, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS requirement_progress (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  "table" INTEGER NOT NULL, category TEXT NOT NULL, label TEXT NOT NULL,
  value TEXT NOT NULL, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS gpa_summary (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  scope TEXT NOT NULL, gpa REAL, gpt REAL, earned_credits REAL NOT NULL, pass_rate REAL,
  fetched_at TEXT NOT NULL,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS gpa_by_term (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  cells TEXT NOT NULL, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS academic_calendar (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  academic_year INTEGER, quarter TEXT, teaching_ranges TEXT, exam_ranges TEXT,
  date TEXT NOT NULL, day_type TEXT NOT NULL, replacement_day INTEGER, label TEXT NOT NULL,
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS departments (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  admission_year INTEGER NOT NULL, name TEXT NOT NULL, syllabus_scope TEXT NOT NULL,
  unit_code TEXT NOT NULL, guide_pdf TEXT NOT NULL, cohort_year INTEGER, recommended TEXT,
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS recommended_courses (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  admission_year INTEGER NOT NULL, department_id TEXT NOT NULL, category TEXT NOT NULL,
  level INTEGER NOT NULL, code TEXT NOT NULL, code_alias TEXT, "group" TEXT NOT NULL,
  mark TEXT, title TEXT NOT NULL, credits TEXT, competencies TEXT NOT NULL,
  content TEXT NOT NULL, note TEXT, source_pages TEXT, source_kind TEXT,
  cohort_year INTEGER, department_row_id TEXT,
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS important_dates (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  academic_year INTEGER NOT NULL, start_date TEXT NOT NULL, end_date TEXT NOT NULL,
  label TEXT NOT NULL, category TEXT NOT NULL, source_ids TEXT NOT NULL,
  label_english_source TEXT,
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS class_schedules (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  academic_year INTEGER NOT NULL, course_code TEXT NOT NULL, class_label TEXT,
  offering_ids TEXT NOT NULL, quarters TEXT NOT NULL, source_ids TEXT NOT NULL,
  sessions TEXT NOT NULL,
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS exams (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT, academic_year INTEGER NOT NULL, level TEXT NOT NULL, quarter TEXT NOT NULL,
  course_code TEXT NOT NULL, date TEXT NOT NULL, label TEXT NOT NULL, course_id TEXT,
  class_label TEXT, syllabus_course_id TEXT, periods TEXT, start_time TEXT, end_time TEXT,
  room TEXT, rooms TEXT NOT NULL, status TEXT NOT NULL, notes TEXT,
  source_ids TEXT NOT NULL, source_pages TEXT NOT NULL,
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS exams_by_course ON exams(course_id);
"#;

/// The catalog's search index.
const CATALOG_INDEX_SCHEMA: &str = r#"
CREATE VIRTUAL TABLE offerings_fts USING fts5(
  offering_id UNINDEXED, code, title_ja, title_en, instructors_ja, instructors_en
);
"#;

/// The tables school formats after 1/2 added, which `upgrade_school` adds to
/// an older store: the in-app announcements file (5/6); Isct-Data's subject
/// registry (`d/ty6xqz`), every subject id with the subject it was merged into
/// and the subject each printed code belongs to, and the stored copy of each
/// course file of a year, the hash it was read at and how many offerings it
/// had (7/8); the room table's file (`store::room_table_store`, 13/14); and
/// the syllabus files opened on this device (`store::syllabus_store`, 15/16).
const ADDED_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS announcements (
  format INTEGER PRIMARY KEY, data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS subjects (id TEXT PRIMARY KEY, merged_into TEXT);
CREATE TABLE IF NOT EXISTS subject_codes (code TEXT PRIMARY KEY, subject_id TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS catalog_files (
  year INTEGER NOT NULL, source TEXT NOT NULL, hash TEXT NOT NULL, rows INTEGER NOT NULL,
  PRIMARY KEY (year, source)
);
CREATE TABLE IF NOT EXISTS room_table (
  format INTEGER PRIMARY KEY, data TEXT NOT NULL, rooms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS syllabus_files (
  source TEXT PRIMARY KEY, hash TEXT NOT NULL, checked_at TEXT NOT NULL, data TEXT NOT NULL
);
"#;

/// The campus map's file (`store::campus_map_store`), only in builds that
/// have the map.
#[cfg(feature = "campus-map")]
const CAMPUS_MAP_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS campus_map (
  format INTEGER PRIMARY KEY, hash TEXT NOT NULL, data BLOB NOT NULL, units INTEGER NOT NULL
);
"#;

/// Courses merged when their sources are written (`store::course_merge`),
/// and whether every course has been merged once.
const MERGED_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS merged_courses (
  place TEXT PRIMARY KEY NOT NULL, edit_version TEXT, id TEXT NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, source_key TEXT, offering_id TEXT,
  names TEXT, lms_course_id INTEGER, code TEXT NOT NULL, title TEXT NOT NULL,
  instructor TEXT NOT NULL, credits REAL NOT NULL, credit_split TEXT NOT NULL,
  instruction_language TEXT NOT NULL, color TEXT NOT NULL, meetings TEXT NOT NULL,
  source TEXT NOT NULL, url TEXT, last_seen_at TEXT, missing_since TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS merged_courses_by_id ON merged_courses(id);
CREATE TABLE IF NOT EXISTS merged_memberships (
  place TEXT PRIMARY KEY NOT NULL, id TEXT NOT NULL, rev INTEGER NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, course_id TEXT NOT NULL,
  status TEXT NOT NULL, evidence TEXT NOT NULL, source_key TEXT,
  last_seen_at TEXT, missing_since TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS merged_memberships_by_course ON merged_memberships(course_id);
CREATE TABLE IF NOT EXISTS merged_terms (
  place TEXT PRIMARY KEY NOT NULL, course_id TEXT NOT NULL, term TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS merged_terms_by_course ON merged_terms(course_id);
CREATE TABLE IF NOT EXISTS merge_state (built INTEGER NOT NULL);
"#;

/// Created through the connection that has db attached as `sync`.
/// Freshness per (dataset, key) and one row per read: see `crate::store::sync_state`.
const SYNC_SCHEMA: &str = r#"
CREATE TABLE dataset_state (
  dataset TEXT NOT NULL, key TEXT NOT NULL,
  fetched_at TEXT, validator TEXT, outcome TEXT, message TEXT,
  failures INTEGER NOT NULL DEFAULT 0, next_eligible TEXT, cursor TEXT,
  last_error TEXT, last_used TEXT, changed_at TEXT, due_marks TEXT,
  PRIMARY KEY (dataset, key)
);
CREATE TABLE sync_runs (
  id INTEGER PRIMARY KEY, run TEXT NOT NULL, dataset TEXT NOT NULL, key TEXT NOT NULL,
  started_at TEXT NOT NULL, finished_at TEXT NOT NULL,
  outcome TEXT NOT NULL, changed INTEGER NOT NULL DEFAULT 0, requests INTEGER,
  bytes INTEGER, source TEXT, error_kind TEXT
);
CREATE INDEX sync_runs_by_finished ON sync_runs(finished_at);
CREATE INDEX sync_runs_by_key ON sync_runs(dataset, key, finished_at);
"#;

/// Creates an empty store at the current schema, in a new generation's
/// directory. It is checked before the index can name it.
pub(super) fn create(path: &Path) -> Result<(), DataError> {
    let mut connection = Connection::open(path)?;
    let transaction = connection.transaction()?;
    create_user(&transaction)?;
    create_school(&transaction)?;
    transaction.pragma_update(None, "user_version", STORE_VERSION)?;
    transaction.commit()?;
    let check: String = connection.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    if check != "ok" {
        return Err(DataError::storage(format!("The new store failed its check: {check}")));
    }
    Ok(())
}

fn create_user(connection: &Connection) -> Result<(), DataError> {
    connection.execute_batch(USER_SCHEMA)?;
    connection.execute_batch(COLUMN_SCHEMA)?;
    connection.execute_batch(ADDED_USER_SCHEMA)?;
    Ok(())
}

fn create_school(connection: &Connection) -> Result<(), DataError> {
    connection.execute_batch(CATALOG_INDEX_SCHEMA)?;
    connection.execute_batch(READ_SCHEMA)?;
    connection.execute_batch(ADDED_SCHEMA)?;
    #[cfg(feature = "campus-map")]
    connection.execute_batch(CAMPUS_MAP_SCHEMA)?;
    connection.execute_batch(MERGED_SCHEMA)?;
    connection.execute_batch(SYNC_SCHEMA)?;
    Ok(())
}

/// Brings school tables of an older format of this build (1/2 of 1.4.0, 3/4,
/// 5/6, 7/8, 9/10, 11/12, 13/14, 15/16, 17/18) forward in place, inside the
/// caller's transaction: every school row stays, as the columns of its table
/// ([`convert_json_rows`]), so an upgrade is not seen even offline or signed
/// out. Returns `false` for any other format (a newer one, or the other
/// build's).
///
/// Earlier schema additions include `dataset_state`'s change
/// time and due marks (3/4; a store of 3/4 may have either), the tables of
/// [`ADDED_SCHEMA`], and the campus map's in builds that have it. The sync
/// records of 教務's course search (`catalog.official`, which no longer
/// exists) go. Below 9/10 every other key falls due now, so the first sync
/// reads again what an older version stored while its rows stay on screen;
/// from 9/10 on a store holds what this format stores, beside two tables
/// nothing wrote (9/10) and, below 17/18, offerings that do not say whether
/// their syllabus is written: the course catalog alone is read again.
///
/// The offerings 教務 stored stay: they name the courses on the timetable
/// until Isct-Data's course file of their year replaces them (`apply_courses`
/// marks the ones it does not list missing), and a past year has no other
/// catalog. The courses merged from them are merged again by the first write
/// after the store opens, which its defaults are.
pub(super) fn upgrade_school(transaction: &Transaction<'_>, from: i64) -> Result<bool, DataError> {
    if !(1..SCHOOL_SCHEMA_VERSION).contains(&from) || from % 2 != SCHOOL_SCHEMA_VERSION % 2 {
        return Ok(false);
    }
    let columns: Vec<String> = {
        let mut statement = transaction.prepare("PRAGMA table_info(dataset_state)")?;
        let columns = statement
            .query_map([], |row| row.get(1))?
            .collect::<Result<_, _>>()?;
        columns
    };
    for column in ["changed_at", "due_marks"] {
        if !columns.iter().any(|known| known == column) {
            transaction
                .execute_batch(&format!("ALTER TABLE dataset_state ADD COLUMN {column} TEXT;"))?;
        }
    }
    transaction.execute_batch(
        "DROP TABLE IF EXISTS timetable_courses; DROP TABLE IF EXISTS memberships;",
    )?;
    transaction.execute_batch(ADDED_SCHEMA)?;
    #[cfg(feature = "campus-map")]
    transaction.execute_batch(CAMPUS_MAP_SCHEMA)?;
    transaction.execute_batch(
        "DELETE FROM dataset_state WHERE dataset='catalog.official';
         DELETE FROM sync_runs WHERE dataset='catalog.official';
         DELETE FROM settings WHERE key LIKE 'kyomuSearchOptions:%';",
    )?;
    convert_json_rows(transaction)?;
    transaction.execute_batch("DROP TABLE IF EXISTS merged_rows;")?;
    transaction.execute_batch(MERGED_SCHEMA)?;
    transaction.execute("DELETE FROM merge_state", [])?;
    if from < SAME_ROWS_FROM {
        let keys: Vec<(String, String)> = {
            let mut statement = transaction.prepare("SELECT dataset, key FROM dataset_state")?;
            let keys = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?;
            keys
        };
        let now = app_infra::clock::now();
        for (dataset, key) in keys {
            if let Some(dataset) = Dataset::parse(&dataset) {
                crate::store::sync_state::mark_due(transaction, &Key::new(dataset, key), now)?;
            }
        }
    }
    if from < SYLLABUS_WRITTEN_FROM {
        read_again(transaction, Dataset::Reference, "courses/")?;
    }
    transaction.pragma_update(None, "user_version", STORE_VERSION)?;
    Ok(true)
}

/// Makes every key of `dataset` whose name starts with `prefix` due, and
/// forgets its validator: without one a file is downloaded whole.
fn read_again(
    transaction: &Transaction<'_>,
    dataset: Dataset,
    prefix: &str,
) -> Result<(), DataError> {
    let keys: Vec<String> = transaction
        .prepare(
            "UPDATE dataset_state SET validator=NULL
             WHERE dataset=?1 AND key LIKE ?2 || '%' RETURNING key",
        )?
        .query_map([dataset.name(), prefix], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for key in keys {
        let key = Key::new(dataset, key);
        crate::store::sync_state::mark_due(transaction, &key, app_infra::clock::now())?;
    }
    Ok(())
}

/// Gives the school tables an older format kept as JSON rows their columns.
/// A row that cannot be read is left out, and what it came from is read again.
fn convert_json_rows(transaction: &Transaction<'_>) -> Result<(), DataError> {
    let mut json = Vec::new();
    for school in SCHOOL_TABLES {
        if has_json_rows(transaction, school.table.name)? {
            json.push(school);
        }
    }
    for school in &json {
        set_aside(transaction, school.table.name)?;
    }
    let room_changes = has_json_rows(transaction, "room_changes")?;
    if room_changes {
        set_aside(transaction, "room_changes")?;
    }
    transaction.execute_batch(READ_SCHEMA)?;
    if room_changes {
        course_rooms::convert(transaction)?;
        transaction.execute_batch("DROP TABLE room_changes_json;")?;
    }
    let mut unread = BTreeSet::new();
    for school in json {
        let left_out = convert_table(transaction, school)?;
        if left_out > 0 {
            log::warn!(target: "app_local::store", "{left_out} rows of {} could not be read and are fetched again", school.table.name);
            unread.extend(school.read_by);
        }
        transaction.execute_batch(&format!("DROP TABLE {}_json;", school.table.name))?;
    }
    for (dataset, prefix) in &unread {
        read_again(transaction, *dataset, prefix)?;
    }
    // A course read before marks a material it does not know as new, which one
    // that was left out here is not.
    if unread
        .iter()
        .any(|(dataset, _)| *dataset == Dataset::LmsCourse)
    {
        transaction.execute(
            "UPDATE dataset_state SET fetched_at=NULL WHERE dataset=?1",
            [Dataset::LmsCourse.name()],
        )?;
    }
    Ok(())
}

/// Whether `table` keeps its rows as JSON, as older formats did: a table with
/// a column per field is `STRICT`, and no older one was.
fn has_json_rows(transaction: &Transaction<'_>, table: &str) -> Result<bool, DataError> {
    Ok(transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_list(?1) WHERE schema='main' AND strict=0)",
        [table],
        |row| row.get(0),
    )?)
}

/// Renames a table of JSON rows to `<table>_json`. Its indexes go, so that the
/// new table can have theirs.
fn set_aside(transaction: &Transaction<'_>, table: &str) -> Result<(), DataError> {
    let indexes: Vec<String> = transaction
        .prepare(
            "SELECT name FROM sqlite_master
             WHERE type='index' AND tbl_name=?1 AND sql IS NOT NULL",
        )?
        .query_map([table], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for index in indexes {
        transaction.execute_batch(&format!("DROP INDEX {index};"))?;
    }
    transaction.execute_batch(&format!("ALTER TABLE {table} RENAME TO {table}_json;"))?;
    Ok(())
}

/// Stores each row of `<table>_json` as the columns of `table`; returns how
/// many could not be read. Queries went by the columns beside the JSON, so
/// these say whether a row is missing or deleted.
fn convert_table(transaction: &Transaction<'_>, school: &SchoolTable) -> Result<usize, DataError> {
    let table = school.table.name;
    let mut left_out = 0;
    let mut statement = transaction.prepare(&format!(
        "SELECT value, hash, missing_since, deleted_at, last_seen_at FROM {table}_json"
    ))?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let mut record: Value = serde_json::from_str(&row.get::<_, String>(0)?).unwrap_or_default();
        if let Some(object) = record.as_object_mut() {
            for (field, column) in [("missingSince", 2), ("deletedAt", 3)] {
                object.insert(field.into(), row.get::<_, Option<String>>(column)?.into());
            }
            if let Some(seen) = row.get::<_, Option<String>>(4)? {
                object.insert("lastSeenAt".into(), seen.into());
            }
        }
        match (school.convert)(transaction, &record, row.get(1)?) {
            Err(DataError::InvalidInput(error)) => {
                log::warn!(target: "app_local::store", "A row was left out: {error}");
                left_out += 1;
            }
            converted => converted?,
        }
    }
    Ok(left_out)
}

/// Brings a store of an older, known user format to this one in place, inside
/// the caller's transaction (slotledger `7crxyp`): its tables gain what the
/// newer format has, and the version names the user format reached with the
/// store's school format unchanged. The rows of a store without a document
/// become one here, while their tables have the old format; the tables are
/// generated from it when the store opens (`user_document::ensure`). The
/// scheduled tasks, which are in no document, are converted here. False for a
/// format this build does not know.
pub(super) fn upgrade_user(
    transaction: &Transaction<'_>,
    from: i64,
    school: i64,
) -> Result<bool, DataError> {
    if !(OLDEST_USER_SCHEMA..USER_SCHEMA_VERSION).contains(&from) {
        return Ok(false);
    }
    transaction.execute_batch(ADDED_USER_SCHEMA)?;
    // The old JSON rows must still exist while we convert the document.
    let json_tables = json_tables(transaction)?;
    user_document::convert_older(transaction, &json_tables)?;
    for table in json_tables {
        transaction.execute(
            &format!(
                "INSERT INTO user_hidden_revisions (table_name, id, rev)
                 SELECT ?1, id, rev FROM {table}"
            ),
            [table],
        )?;
        transaction.execute_batch(&format!("DROP TABLE {table};"))?;
    }
    let tasks = has_json_rows(transaction, "scheduled_tasks")?;
    if tasks {
        set_aside(transaction, "scheduled_tasks")?;
    }
    transaction.execute_batch(COLUMN_SCHEMA)?;
    if tasks {
        convert_tasks(transaction)?;
        transaction.execute_batch("DROP TABLE scheduled_tasks_json;")?;
    }
    user_document::mark_stale(transaction)?;
    transaction.pragma_update(None, "user_version", store_version(USER_SCHEMA_VERSION, school))?;
    Ok(true)
}

/// Stores the rows of `scheduled_tasks_json` as the columns of
/// `scheduled_tasks`. One that cannot be read goes to `unread_records` as it
/// was: nothing else has it.
fn convert_tasks(transaction: &Transaction<'_>) -> Result<(), DataError> {
    let mut statement =
        transaction.prepare("SELECT id, value, deleted_at FROM scheduled_tasks_json")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let raw: String = row.get(1)?;
        let mut task: Value = serde_json::from_str(&raw).unwrap_or_default();
        if let Some(object) = task.as_object_mut() {
            object.insert("deletedAt".into(), row.get::<_, Option<String>>(2)?.into());
        }
        match tables::from_row::<ScheduledTask>(&task) {
            Ok(task) => upsert(transaction, &task)?,
            Err(error) => {
                log::warn!(target: "app_local::store", "A row was set aside: {error}");
                transaction.execute(
                    "INSERT INTO unread_records (table_name, id, value) VALUES (?1, ?2, ?3)",
                    ("scheduled_tasks", row.get::<_, String>(0)?, raw),
                )?;
            }
        }
    }
    Ok(())
}

/// The tables of the document whose rows an older format left as JSON.
fn json_tables(transaction: &Transaction<'_>) -> Result<Vec<&'static str>, DataError> {
    let mut tables = Vec::new();
    for table in USER_BACKUP_TABLES {
        if has_json_rows(transaction, table)? {
            tables.push(*table);
        }
    }
    Ok(tables)
}

/// Drops every table that is not a user table, of whatever school format, and
/// creates the current ones, inside the caller's transaction: a reset or a
/// format change leaves either the old caches or empty ones. Virtual tables go
/// first; they drop their shadow tables themselves.
pub(super) fn recreate_cache(transaction: &Transaction<'_>) -> Result<(), DataError> {
    let mut statement = transaction.prepare(
        "SELECT name FROM sqlite_master
         WHERE type='table' AND name NOT LIKE 'sqlite_%'
         ORDER BY sql LIKE 'CREATE VIRTUAL TABLE%' DESC, name",
    )?;
    let tables: Vec<String> = statement
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    drop(statement);
    for table in tables
        .iter()
        .filter(|table| !USER_TABLES.contains(&table.as_str()))
    {
        transaction.execute_batch(&format!("DROP TABLE IF EXISTS \"{table}\";"))?;
    }
    create_school(transaction)?;
    transaction.pragma_update(None, "user_version", STORE_VERSION)?;
    Ok(())
}

/// The schema in one in-memory connection, for code that writes through a
/// transaction and is tested without a store.
pub fn open_in_memory() -> Result<Connection, DataError> {
    let mut connection = Connection::open_in_memory()?;
    create_user(&connection)?;
    create_school(&connection)?;
    connection.pragma_update(None, "user_version", STORE_VERSION)?;
    super::connection::forbid_truncate(&mut connection)?;
    Ok(connection)
}

#[cfg(test)]
#[path = "../tests/data__migrations.rs"]
mod tests;
