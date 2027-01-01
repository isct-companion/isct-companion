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
use super::DataError;
use rusqlite::{Connection, Transaction};
use std::path::Path;

mod baseline;
mod legacy;
pub(super) use legacy::{upgrade_school, upgrade_user};

pub(super) const STORE_FILE: &str = "store.db";
/// The user tables' format (slotledger `7crxyp`). Version 4 adds
/// `session_records`, the person's class-session changes as records. Version 5
/// adds `user_document`, which the other user tables are generated from
/// (`approach/cloud-record-merge`). Version 6 appends changes between checkpoints.
/// Version 7 gives `personal_events` and `course_overrides` a column per field
/// (`store::user_tables`). Version 8 remembers the last local revision of a
/// record while this version cannot show it. Version 9 gives the other tables
/// the document generates a column per field, and version 10 `scheduled_tasks`.
/// Version 11 separates settings by owner and stores credit components as numbers.
pub(crate) const USER_SCHEMA_VERSION: i64 = 11;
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
/// (`store::school_tables`). Versions 21/22 normalize recommendations and use stable search row ids.
#[cfg(not(feature = "campus-map"))]
pub(crate) const SCHOOL_SCHEMA_VERSION: i64 = 21;
#[cfg(feature = "campus-map")]
pub(crate) const SCHOOL_SCHEMA_VERSION: i64 = 22;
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
    "synced_settings",
    "local_settings",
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
    "school_identity",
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
CREATE TABLE IF NOT EXISTS course_keys (
  key TEXT PRIMARY KEY NOT NULL, course_id TEXT NOT NULL, updated_at TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS course_keys_by_course ON course_keys(course_id);
CREATE TABLE IF NOT EXISTS synced_settings (
  key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL CHECK(json_valid(value)), hash TEXT NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  source TEXT, deleted_at TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS local_settings (
  key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL CHECK(json_valid(value)), hash TEXT NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  source TEXT, deleted_at TEXT
) STRICT;
"#;

const IDENTITY_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS school_identity (
  key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL CHECK(json_valid(value)), hash TEXT NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  source TEXT, deleted_at TEXT
) STRICT;
"#;

/// The user tables with a column per field, each the fields of its struct
/// (`store::user_tables`). All but `scheduled_tasks` are generated from the
/// document, so an upgrade creates them anew.
const COLUMN_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS manual_courses (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, source_key TEXT, offering_id TEXT,
  names TEXT, lms_course_id INTEGER, code TEXT NOT NULL, title TEXT NOT NULL,
  instructor TEXT NOT NULL, credits REAL NOT NULL, lecture_credits REAL NOT NULL,
  exercise_credits REAL NOT NULL, lab_credits REAL NOT NULL,
  instruction_language TEXT NOT NULL, color TEXT NOT NULL, meetings TEXT NOT NULL CHECK(json_valid(meetings)),
  source TEXT NOT NULL, url TEXT, last_seen_at TEXT, missing_since TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS manual_memberships (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, course_id TEXT NOT NULL,
  status TEXT NOT NULL, evidence TEXT NOT NULL, source_key TEXT,
  last_seen_at TEXT, missing_since TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS plan_items (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, offering_id TEXT, course_id TEXT,
  state TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS personal_events (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, title TEXT NOT NULL, room TEXT NOT NULL,
  days TEXT NOT NULL CHECK(json_valid(days)), start_time TEXT NOT NULL, end_time TEXT NOT NULL, color TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS calendar_exceptions (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  date TEXT NOT NULL, exception_type TEXT NOT NULL, replacement_day INTEGER,
  label TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS assignment_marks (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source_key TEXT NOT NULL, assignment_id TEXT, hidden INTEGER NOT NULL CHECK(hidden IN (0,1)),
  pinned INTEGER CHECK(pinned IN (0,1)), completed_at TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS intensive_schedules (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  course_id TEXT NOT NULL, "from" TEXT NOT NULL, "to" TEXT NOT NULL,
  periods TEXT NOT NULL CHECK(json_valid(periods)), days TEXT CHECK(days IS NULL OR json_valid(days)), room TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS subscriptions (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  url TEXT NOT NULL, kind TEXT NOT NULL, enabled INTEGER NOT NULL CHECK(enabled IN (0,1))
) STRICT;
CREATE TABLE IF NOT EXISTS schedule_overrides (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  target_key TEXT NOT NULL, target_kind TEXT, course_id TEXT, date TEXT,
  periods TEXT CHECK(periods IS NULL OR json_valid(periods)), start_time TEXT, end_time TEXT, room TEXT, title TEXT,
  hidden INTEGER NOT NULL CHECK(hidden IN (0,1)), mark TEXT, base TEXT, exam TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS session_records (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  course_id TEXT NOT NULL, target TEXT NOT NULL, nearby TEXT, presence TEXT, "when" TEXT,
  room TEXT, mark TEXT, title TEXT, exam TEXT, placed TEXT, history TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS course_overrides (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source_key TEXT NOT NULL, course_id TEXT, title TEXT, instructor TEXT, color TEXT,
  lesson_log TEXT CHECK(lesson_log IS NULL OR json_valid(lesson_log)), extra_classes TEXT CHECK(extra_classes IS NULL OR json_valid(extra_classes)), rooms TEXT CHECK(rooms IS NULL OR json_valid(rooms))
) STRICT;
CREATE TABLE IF NOT EXISTS scheduled_tasks (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  name TEXT NOT NULL, action TEXT NOT NULL, hook_id TEXT, schedule TEXT NOT NULL,
  enabled INTEGER NOT NULL CHECK(enabled IN (0,1)), last_occurrence_at TEXT, last_run_at TEXT, last_result TEXT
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
  id INTEGER PRIMARY KEY CHECK (id=1), data BLOB NOT NULL, stale INTEGER NOT NULL DEFAULT 0 CHECK(stale IN (0,1))
) STRICT;
CREATE TABLE IF NOT EXISTS user_changes (
  seq INTEGER PRIMARY KEY, version TEXT NOT NULL, data BLOB NOT NULL, latest_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS user_direct_tables (name TEXT PRIMARY KEY NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS user_hidden_revisions (
  table_name TEXT NOT NULL, id TEXT NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  PRIMARY KEY (table_name, id)
) STRICT;
CREATE TABLE IF NOT EXISTS unread_records (
  table_name TEXT NOT NULL, id TEXT NOT NULL, value TEXT NOT NULL,
  PRIMARY KEY (table_name, id)
) STRICT;
"#;

/// The school's records, each table the fields of its struct
/// (`store::school_tables`). Versions 21/22 normalize recommendations and use stable search row ids. `hash` is of what the last read of the row said.
const READ_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS lms_courses (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  lms_id INTEGER NOT NULL, offering_id TEXT, shortname TEXT NOT NULL, title TEXT NOT NULL,
  year INTEGER, quarters TEXT NOT NULL CHECK(json_valid(quarters)), url TEXT NOT NULL, hidden INTEGER NOT NULL CHECK(hidden IN (0,1)),
  timetables TEXT NOT NULL CHECK(json_valid(timetables)), sections TEXT NOT NULL CHECK(json_valid(sections)), hash TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS lms_courses_by_lms_id ON lms_courses(lms_id);
CREATE INDEX IF NOT EXISTS lms_courses_by_offering ON lms_courses(offering_id);
CREATE TABLE IF NOT EXISTS lms_items (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, course_id TEXT NOT NULL, session INTEGER NOT NULL, title TEXT NOT NULL,
  material_type TEXT NOT NULL, name TEXT, source_key TEXT, cmid INTEGER, lms_course_id INTEGER,
  section_id INTEGER, section_number INTEGER, section_title TEXT, module TEXT, visible INTEGER CHECK(visible IN (0,1)),
  url TEXT, modified INTEGER, new_at TEXT, source TEXT NOT NULL, last_seen_at TEXT,
  missing_since TEXT, hash TEXT NOT NULL, resource_url TEXT, folder_files TEXT CHECK(folder_files IS NULL OR json_valid(folder_files)),
  forum_posts TEXT CHECK(forum_posts IS NULL OR json_valid(forum_posts)), body_html TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS lms_items_by_cmid ON lms_items(cmid);
CREATE INDEX IF NOT EXISTS lms_items_by_lms_course ON lms_items(lms_course_id);
CREATE INDEX IF NOT EXISTS lms_items_by_url ON lms_items(url);
CREATE INDEX IF NOT EXISTS lms_items_by_resource_url ON lms_items(resource_url);
CREATE INDEX IF NOT EXISTS lms_items_by_course ON lms_items(course_id);
CREATE TABLE IF NOT EXISTS assignments (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, course_id TEXT NOT NULL, title TEXT NOT NULL, details TEXT NOT NULL,
  due_at TEXT, source_key TEXT, source_url TEXT, lms_cmid INTEGER, lms_course_id INTEGER,
  submission TEXT, grade TEXT, graded_at TEXT, state_read INTEGER CHECK(state_read IN (0,1)), accepts_submission INTEGER CHECK(accepts_submission IN (0,1)),
  takes_files INTEGER CHECK(takes_files IN (0,1)), submission_status TEXT, source TEXT NOT NULL, last_seen_at TEXT,
  missing_since TEXT, hash TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS assignments_by_cmid ON assignments(lms_cmid);
CREATE INDEX IF NOT EXISTS assignments_by_lms_course ON assignments(lms_course_id);
CREATE INDEX IF NOT EXISTS assignments_by_course ON assignments(course_id);
CREATE TABLE IF NOT EXISTS offerings (
  row_id INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  year INTEGER NOT NULL, quarters TEXT NOT NULL CHECK(json_valid(quarters)), code TEXT NOT NULL, class TEXT,
  source_key TEXT, unit_code TEXT, units TEXT, title TEXT NOT NULL, instructors TEXT NOT NULL CHECK(json_valid(instructors)),
  instruction_language TEXT NOT NULL, format TEXT NOT NULL, credits TEXT NOT NULL,
  schedule TEXT NOT NULL, intensive INTEGER NOT NULL CHECK(intensive IN (0,1)), syllabus_url TEXT NOT NULL,
  syllabus_written INTEGER CHECK(syllabus_written IN (0,1)), catalog_file TEXT, last_seen_at TEXT, missing_since TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS offerings_by_year ON offerings(year);
CREATE TABLE IF NOT EXISTS room_changes (
  offering_id TEXT PRIMARY KEY NOT NULL, changed_at TEXT NOT NULL, rooms TEXT NOT NULL CHECK(json_valid(rooms))
) STRICT;
CREATE TABLE IF NOT EXISTS registrations (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  offering_id TEXT NOT NULL, kind TEXT, code TEXT, title TEXT, instructor TEXT,
  schedule TEXT, requirement TEXT, course_state TEXT, declared_only INTEGER CHECK(declared_only IN (0,1)),
  credits TEXT, unit TEXT, unit_total REAL, quarters TEXT CHECK(quarters IS NULL OR json_valid(quarters)), effective_credits REAL,
  inactive_quarters TEXT, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS registration_states (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  state TEXT NOT NULL, raw TEXT NOT NULL, saved_at TEXT, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS grades (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  category TEXT NOT NULL, title TEXT NOT NULL, code TEXT, instructor TEXT,
  recommended TEXT, credits TEXT, effective_credits REAL, result TEXT,
  quarter TEXT, completed TEXT, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS requirement_progress (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  "table" INTEGER NOT NULL, category TEXT NOT NULL, label TEXT NOT NULL,
  value TEXT NOT NULL, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS gpa_summary (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  scope TEXT NOT NULL, gpa REAL, gpt REAL, earned_credits REAL NOT NULL, pass_rate REAL,
  fetched_at TEXT NOT NULL,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT, hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS gpa_by_term (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  cells TEXT NOT NULL CHECK(json_valid(cells)), hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS academic_calendar (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  academic_year INTEGER, quarter TEXT, teaching_ranges TEXT, exam_ranges TEXT,
  date TEXT NOT NULL, day_type TEXT NOT NULL, replacement_day INTEGER, label TEXT NOT NULL,
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS departments (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  admission_year INTEGER NOT NULL, name TEXT NOT NULL, syllabus_scope TEXT NOT NULL,
  unit_code TEXT NOT NULL, guide_pdf TEXT NOT NULL,
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS recommended_courses (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  admission_year INTEGER NOT NULL, department_id TEXT NOT NULL, category TEXT NOT NULL,
  level INTEGER NOT NULL, code TEXT NOT NULL, code_alias TEXT CHECK(code_alias IS NULL OR json_valid(code_alias)), "group" TEXT NOT NULL,
  mark TEXT, title TEXT NOT NULL, credits TEXT, competencies TEXT NOT NULL CHECK(json_valid(competencies)),
  content TEXT NOT NULL, note TEXT, source_pages TEXT CHECK(source_pages IS NULL OR json_valid(source_pages)), source_kind TEXT,
  position INTEGER NOT NULL CHECK(position >= 0),
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS important_dates (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  academic_year INTEGER NOT NULL, start_date TEXT NOT NULL, end_date TEXT NOT NULL,
  label TEXT NOT NULL, category TEXT NOT NULL, source_ids TEXT NOT NULL CHECK(json_valid(source_ids)),
  label_english_source TEXT,
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS class_schedules (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  academic_year INTEGER NOT NULL, course_code TEXT NOT NULL, class_label TEXT,
  offering_ids TEXT NOT NULL CHECK(json_valid(offering_ids)), quarters TEXT NOT NULL CHECK(json_valid(quarters)), source_ids TEXT NOT NULL CHECK(json_valid(source_ids)),
  sessions TEXT NOT NULL CHECK(json_valid(sessions)),
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS exams (
  id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT, academic_year INTEGER NOT NULL, level TEXT NOT NULL, quarter TEXT NOT NULL,
  course_code TEXT NOT NULL, date TEXT NOT NULL, label TEXT NOT NULL, course_id TEXT,
  class_label TEXT, syllabus_course_id TEXT, periods TEXT CHECK(periods IS NULL OR json_valid(periods)), start_time TEXT, end_time TEXT,
  room TEXT, rooms TEXT NOT NULL CHECK(json_valid(rooms)), status TEXT NOT NULL, notes TEXT,
  source_ids TEXT NOT NULL CHECK(json_valid(source_ids)), source_pages TEXT NOT NULL CHECK(json_valid(source_pages)),
  provenance TEXT, source TEXT, source_key TEXT, last_seen_at TEXT, missing_since TEXT,
  hash TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS exams_by_course ON exams(course_id);
"#;

/// Lookups that otherwise scan inventories by their encoded ids.
const LOOKUP_SCHEMA: &str = r#"
CREATE INDEX IF NOT EXISTS registrations_by_offering ON registrations(offering_id);
CREATE INDEX IF NOT EXISTS assignments_by_source ON assignments(source_key) WHERE source_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS assignments_open ON assignments(lms_cmid)
  WHERE submission='open' AND missing_since IS NULL AND lms_cmid IS NOT NULL;
CREATE INDEX IF NOT EXISTS guide_by_year ON recommended_courses(admission_year, department_id, position)
  WHERE missing_since IS NULL;
CREATE INDEX IF NOT EXISTS exams_by_year ON exams(academic_year, level, quarter) WHERE missing_since IS NULL;
CREATE INDEX IF NOT EXISTS schedules_by_year ON class_schedules(academic_year) WHERE missing_since IS NULL;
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
) STRICT;
CREATE TABLE IF NOT EXISTS subjects (id TEXT PRIMARY KEY NOT NULL, merged_into TEXT) STRICT;
CREATE TABLE IF NOT EXISTS subject_codes (code TEXT PRIMARY KEY NOT NULL, subject_id TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS catalog_files (
  year INTEGER NOT NULL, source TEXT NOT NULL, hash TEXT NOT NULL, rows INTEGER NOT NULL,
  PRIMARY KEY (year, source)
) STRICT;
CREATE TABLE IF NOT EXISTS room_table (
  format INTEGER PRIMARY KEY, data TEXT NOT NULL, rooms INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS syllabus_files (
  source TEXT PRIMARY KEY NOT NULL, hash TEXT NOT NULL, checked_at TEXT NOT NULL, data TEXT NOT NULL
) STRICT;
"#;

/// The campus map's file (`store::campus_map_store`), only in builds that
/// have the map.
#[cfg(feature = "campus-map")]
const CAMPUS_MAP_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS campus_map (
  format INTEGER PRIMARY KEY, hash TEXT NOT NULL, data BLOB NOT NULL, units INTEGER NOT NULL
) STRICT;
"#;

/// Courses merged when their sources are written (`store::course_merge`),
/// and whether every course has been merged once.
const MERGED_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS merged_courses (
  place TEXT PRIMARY KEY NOT NULL, edit_version TEXT, id TEXT NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
  kind TEXT NOT NULL, term_id TEXT NOT NULL, source_key TEXT, offering_id TEXT,
  names TEXT, lms_course_id INTEGER, code TEXT NOT NULL, title TEXT NOT NULL,
  instructor TEXT NOT NULL, credits REAL NOT NULL, lecture_credits REAL NOT NULL,
  exercise_credits REAL NOT NULL, lab_credits REAL NOT NULL,
  instruction_language TEXT NOT NULL, color TEXT NOT NULL, meetings TEXT NOT NULL CHECK(json_valid(meetings)),
  source TEXT NOT NULL, url TEXT, last_seen_at TEXT, missing_since TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS merged_courses_by_id ON merged_courses(id);
CREATE TABLE IF NOT EXISTS merged_memberships (
  place TEXT PRIMARY KEY NOT NULL, id TEXT NOT NULL, rev INTEGER NOT NULL CHECK(rev >= 0),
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
CREATE TABLE IF NOT EXISTS merge_state (built INTEGER NOT NULL) STRICT;
"#;

/// Freshness per (dataset, key) and one row per read: see `crate::store::sync_state`.
const SYNC_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS dataset_state (
  dataset TEXT NOT NULL, key TEXT NOT NULL,
  fetched_at TEXT, validator TEXT, outcome TEXT, message TEXT,
  failures INTEGER NOT NULL DEFAULT 0, next_eligible TEXT, cursor TEXT,
  last_error TEXT, last_used TEXT, changed_at TEXT, due_marks TEXT,
  PRIMARY KEY (dataset, key)
) STRICT;
CREATE TABLE IF NOT EXISTS sync_runs (
  id INTEGER PRIMARY KEY, run TEXT NOT NULL, dataset TEXT NOT NULL, key TEXT NOT NULL,
  started_at TEXT NOT NULL, finished_at TEXT NOT NULL,
  outcome TEXT NOT NULL, changed INTEGER NOT NULL DEFAULT 0, requests INTEGER,
  bytes INTEGER, source TEXT, error_kind TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS sync_runs_by_finished ON sync_runs(finished_at);
CREATE INDEX IF NOT EXISTS sync_runs_by_key ON sync_runs(dataset, key, finished_at);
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
    connection.execute_batch(IDENTITY_SCHEMA)?;
    connection.execute_batch(CATALOG_INDEX_SCHEMA)?;
    connection.execute_batch(READ_SCHEMA)?;
    connection.execute_batch(ADDED_SCHEMA)?;
    #[cfg(feature = "campus-map")]
    connection.execute_batch(CAMPUS_MAP_SCHEMA)?;
    connection.execute_batch(MERGED_SCHEMA)?;
    connection.execute_batch(SYNC_SCHEMA)?;
    connection.execute_batch(LOOKUP_SCHEMA)?;
    Ok(())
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
