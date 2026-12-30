//! Owns the database, its views and commit notifications, leaving import policy to callers.
pub mod announcements;
mod backup_store;
#[cfg(feature = "campus-map")]
mod campus_map_store;
mod catalog_drafts;
mod catalog_store;
mod changes;
mod connection;
pub mod course_keys;
mod course_merge;
mod course_rooms;
pub(crate) use course_rooms::{own_offerings, record_changes};
mod defaults;
mod error;
#[cfg(feature = "agent")]
pub mod ledger_store;
mod lms_store;
pub mod migrations;
mod record;
pub mod record_file;
mod records;
mod reset_store;
mod restore_preview;
mod room_table_store;
pub mod root;
mod school_projection;
mod school_tables;
mod session_records;
mod syllabus_store;
pub mod sync_state;
mod table_changes;
mod tables;
pub(crate) mod user_document;
mod user_tables;
pub mod versioned;
mod views;
pub mod workspace_changes;
mod workspace_write;
#[cfg(any(test, feature = "test-support"))]
use workspace_write::delete_user_record_in_transaction;
use workspace_write::put_user_record_in_transaction;
#[cfg(feature = "agent")]
pub use workspace_write::AgentWriteError;
pub use workspace_write::WorkspaceWrite;

use app_rules::announcements::{next_boundary, DISMISSED};
use app_rules::merge::local_edit;
use app_rules::school::site::SchoolSite;
use app_rules::school::styles::{of_site, settings_key, updated};
use app_rules::workspace::changes::WorkspaceChange;
use app_rules::workspace::checks::{validate_local_record, validate_user_record};
use app_rules::workspace::records::{normalize_optional_nulls, string_field};
use app_rules::workspace::settings::{
    retire_providers, settings_parts, synced_preference, validate_setting, validate_settings,
};
#[cfg(feature = "campus-map")]
pub use campus_map_store::{campus_map_units, put_campus_map};
pub use catalog_store::{known_course_files, KnownCourseFiles};
pub(crate) use course_keys::settle as settle_courses;
use defaults::*;
pub use lms_store::{lms_course, strip_lms_course};
#[cfg(any(test, feature = "test-support"))]
pub(crate) use records::upsert_row;
use records::*;
pub(crate) use records::{offering_course_id, resolve_course_id};
pub use room_table_store::{put_room_table, room_table_rooms};
pub use syllabus_store::SyllabusFile;

#[cfg(feature = "agent")]
pub use root::StoreKind;
pub use {root::StoreOpenError, root::StorePaths, root::StoreRoot};

pub use changes::CommitObserver;
pub use changes::WorkspaceChangeSource;
pub use connection::commit_on;
pub(crate) use connection::commit_then;
pub use error::DataError;
pub use restore_preview::{
    RestoreChanges, RestoreEffect, RestoreField, RestoreItem, RestoreSection, RestoreText,
};

use chrono::Datelike;
use rusqlite::{params, OptionalExtension};
/// What [`DataStore::write`] hands its callers. The crates above name these only
/// to hand them back to the functions here; none runs a statement on one.
pub use rusqlite::{Connection, Transaction};
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, PoisonError, RwLock,
};
use uuid::Uuid;

const COLLECTIONS: &[(&str, &str)] = &[
    ("assignments", "assignments"),
    ("materials", "lms_items"),
    ("events", "personal_events"),
    ("planItems", "plan_items"),
    ("exceptions", "calendar_exceptions"),
    ("intensiveSchedules", "intensive_schedules"),
    ("academicCalendar", "academic_calendar"),
    ("gpaSummary", "gpa_summary"),
    ("departments", "departments"),
    ("recommendedCourses", "recommended_courses"),
    ("importantDates", "important_dates"),
    ("classSchedules", "class_schedules"),
    ("scheduleOverrides", "schedule_overrides"),
    ("sessionRecords", "session_records"),
    ("subscriptions", "subscriptions"),
    ("scheduledTasks", "scheduled_tasks"),
];

/// School record tables: rows a sync no longer finds keep
/// `missing_since` and are hidden from reads.
const SCHOOL_CACHE_TABLES: &[&str] = &[
    "assignments",
    "offerings",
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
];

/// "Allow AI agents to write to LMS": off unless agent access itself is on.
#[cfg(feature = "agent")]
fn lms_writes_enabled_in(connection: &Connection) -> Result<bool, DataError> {
    Ok(read_setting(connection, "devicePreferences")?.is_some_and(|value| {
        value.pointer("/agentAccess/enabled") == Some(&Value::Bool(true))
            && value.pointer("/agentAccess/lmsWrites") == Some(&Value::Bool(true))
    }))
}

fn agent_access_enabled_in(connection: &Connection) -> Result<bool, DataError> {
    Ok(read_setting(connection, "devicePreferences")?
        .and_then(|value| {
            value
                .pointer("/agentAccess/enabled")
                .and_then(Value::as_bool)
        })
        .unwrap_or(false))
}

/// One store: the store.db of the data folder's active generation (`root`), on
/// the connections of `connection`.
///
/// A transaction commits every table it wrote or none, across a crash and a
/// failed write too, such as a school ingest that pins a course id in
/// `course_keys` while it writes school rows and their freshness. Readers see a
/// commit whole.
#[derive(Clone)]
pub struct DataStore {
    // Before `connections`: its read connection must close before the write
    // connection does (see `connection::Connections`).
    view_reader: Arc<Mutex<views::ViewReader>>,
    connections: Arc<connection::Connections>,
    /// The folder's lock and paths; the last clone releases the lock.
    root: Arc<StoreRoot>,
    observer: changes::Observer,
    /// Moves after every commit that changed `offerings`; catalog read
    /// caches key on it (see [`DataStore::catalog_version`]).
    catalog_version: Arc<AtomicU64>,
    /// The parsed room table (`shared_rooms`).
    rooms: Arc<room_table_store::SharedRooms>,
    commit_seq: CommitSeq,
    table_versions: TableVersions,
}

/// Counts this store's commits that changed rows, from 0 when it opened. It
/// moves after the commit has landed, so a reader that reads it before the
/// rows stamps them with a sequence no newer than what they hold: a query
/// result carries the sequence read before its data, an event or a write's
/// result the one read after its commit, and a shell drops a result older
/// than the newest change it has heard of.
#[derive(Clone, Default)]
pub struct CommitSeq(Arc<AtomicU64>);

impl CommitSeq {
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }

    fn advance(&self) -> u64 {
        self.0.fetch_add(1, Ordering::AcqRel) + 1
    }
}

/// The commit (`CommitSeq`) that last changed each table of this store, since
/// it opened. Every write of the app goes through this store, so these tell
/// what changed the way `PRAGMA data_version` does, table by table. They move
/// after a commit has landed and before its write lock is released
/// ([`DataStore::committed_tables`]).
#[derive(Clone, Default)]
pub(crate) struct TableVersions(Arc<RwLock<HashMap<String, u64>>>);

impl TableVersions {
    /// The settings keys commits after `as_of` wrote
    /// (`connection::setting_table`), or `None` when one of them wrote
    /// settings without naming its key.
    pub(crate) fn settings_keys_since(&self, as_of: u64) -> Option<Vec<String>> {
        let versions = self.0.read().unwrap_or_else(PoisonError::into_inner);
        let settings = versions.get("settings").copied().unwrap_or(0);
        let mut keys = Vec::new();
        let mut newest = 0;
        for (table, seq) in versions.iter().filter(|(_, seq)| **seq > as_of) {
            if let Some(key) = table.strip_prefix("settings/") {
                if key == "*" {
                    return None;
                }
                keys.push(key.to_owned());
                newest = newest.max(*seq);
            }
        }
        (settings <= as_of || newest == settings).then_some(keys)
    }

    /// The latest commit that changed any of `tables`; 0 when none has.
    pub(crate) fn latest<'a>(&self, tables: impl IntoIterator<Item = &'a str>) -> u64 {
        let versions = self.0.read().unwrap_or_else(PoisonError::into_inner);
        tables
            .into_iter()
            .filter_map(|table| versions.get(table).copied())
            .max()
            .unwrap_or(0)
    }
}

impl DataStore {
    /// Takes the data folder (`StoreRoot::open`: its lock first, then the
    /// active generations, built anew where needed) and opens the store on
    /// it. Also returns whether a store was created or replaced.
    pub fn initialize_dir(directory: PathBuf) -> Result<(Self, bool), DataError> {
        let root = StoreRoot::open(directory)?;
        let connections = connection::Connections::open(root.paths())?;
        let view_reader = views::ViewReader::new(connections.open_reader()?)?;
        let created = root.created();
        let store = Self {
            connections: Arc::new(connections),
            view_reader: Arc::new(Mutex::new(view_reader)),
            root,
            observer: changes::Observer::default(),
            catalog_version: Arc::default(),
            rooms: Arc::default(),
            commit_seq: CommitSeq::default(),
            table_versions: TableVersions::default(),
        };
        store.write(None, ensure_defaults_in)?;
        // Courses the registry named since the last start take their formal
        // ids; the first start after an upgrade folds older ids too.
        store.write(None, course_keys::settle)?;
        // Session changes of the old format become records (`7crxyp`).
        store.convert_legacy_sessions(WorkspaceChangeSource::Scheduler)?;
        Ok((store, created))
    }

    /// The data folder this store owns.
    pub fn root(&self) -> &Arc<StoreRoot> {
        &self.root
    }

    /// Every path of the data folder (`StorePaths`).
    pub fn paths(&self) -> &StorePaths {
        self.root.paths()
    }

    /// A pooled read-only connection.
    fn open(&self) -> Result<connection::Reader<'_>, DataError> {
        self.connections.reader()
    }

    /// Reads from one snapshot on a pooled read-only connection. It waits
    /// for no commit in progress and sees every one that has landed.
    pub fn read<T, E: From<DataError>>(
        &self,
        operation: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut reader = self.open()?;
        let transaction = reader.transaction().map_err(DataError::from)?;
        operation(&transaction)
    }

    pub fn next_announcement_boundary(
        &self,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<Option<chrono::DateTime<chrono::Utc>>, DataError> {
        let connection = self.open()?;
        let feed = crate::store::announcements::stored(&connection)?;
        Ok(next_boundary(&feed, now, crate::store::announcements::running_app()))
    }

    /// The feed did not change, but a temporal read of it did.
    pub fn announcement_boundary_reached(&self) {
        let writer = self.connections.writer();
        let tables = BTreeSet::from(["announcements".to_owned()]);
        self.committed_tables(&tables);
        let seq = self.commit_seq();
        drop(writer);
        self.observer
            .committed(WorkspaceChangeSource::Scheduler, seq, &tables);
    }

    /// Core installs the one observer every clone of this store reports to.
    pub fn observe(&self, observer: Arc<dyn CommitObserver>) {
        self.observer.set(observer);
    }

    /// The one commit path of the store, on its write connection. The
    /// operation runs inside an IMMEDIATE transaction; once it commits with
    /// changed rows, the observer hears `source` and the changed tables.
    /// `None` marks local caches the workspace hint does not cover: catalog
    /// rows, which shells query on demand, and reference cache markers. The
    /// sync engine's catalog reads commit through [`Self::catalog_write`],
    /// which tells shells the year that changed.
    pub fn write<T, E: From<DataError>>(
        &self,
        source: Option<WorkspaceChangeSource>,
        operation: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut writer = self.connections.writer();
        let (value, tables) = commit_on(&mut writer, operation)?;
        self.committed_tables(&tables);
        let seq = self.commit_seq();
        drop(writer);
        if let Some(source) = source {
            self.observer.committed(source, seq, &tables);
        }
        Ok(value)
    }

    /// One commit to `year`'s catalog, which shells query on demand rather
    /// than through the workspace. Once it changed the year's offerings, the
    /// observer hears `catalog_changed`; what it changed in the person's
    /// courses, merged in the same commit, it hears as any other write.
    pub fn catalog_write<T, E: From<DataError>>(
        &self,
        year: u16,
        operation: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut writer = self.connections.writer();
        let (value, tables) = commit_on(&mut writer, operation)?;
        self.committed_tables(&tables);
        let seq = self.commit_seq();
        drop(writer);
        if tables.contains("offerings") {
            self.observer.catalog_changed(year, self.catalog_version());
        }
        let beside = table_changes::beside_catalog(tables);
        self.observer
            .committed(WorkspaceChangeSource::ReferencePull, seq, &beside);
        Ok(value)
    }

    /// The catalog's version in this store. It moves only after a commit
    /// that changed `offerings` has landed, so a reader that reads it before
    /// the rows never stamps older rows with a newer version. Every write of
    /// the app goes through this store (one store per data folder).
    pub fn catalog_version(&self) -> u64 {
        self.catalog_version.load(Ordering::Acquire)
    }

    /// The sequence of the latest commit that changed rows (`CommitSeq`).
    pub fn commit_seq(&self) -> u64 {
        self.commit_seq.get()
    }

    /// Latest committed write affecting these read dependencies. No database read.
    pub fn read_version(&self, reads: &[WorkspaceChange]) -> u64 {
        let versions = self
            .table_versions
            .0
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        versions
            .iter()
            .filter_map(|(table, seq)| {
                table_changes::table_changes(table)
                    .iter()
                    .any(|change| reads.contains(change))
                    .then_some(*seq)
            })
            .max()
            .unwrap_or(0)
    }

    /// A handle that reads `commit_seq` without holding the store.
    pub fn commit_seq_handle(&self) -> CommitSeq {
        self.commit_seq.clone()
    }

    /// After a commit has landed, with the write lock still held, so that a
    /// write holding that lock knows what its transaction starts from, and
    /// before anyone hears of the commit.
    fn committed_tables(&self, tables: &BTreeSet<String>) {
        if !tables.is_empty() {
            let mut versions = self
                .table_versions
                .0
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let seq = self.commit_seq.advance();
            for table in tables {
                versions.insert(table.clone(), seq);
            }
        }
        if tables.contains("offerings") {
            self.catalog_version.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn user_table(table: &str) -> bool {
        matches!(
            table,
            "plan_items"
                | "manual_courses"
                | "manual_memberships"
                | "personal_events"
                | "calendar_exceptions"
                | "assignment_marks"
                | "course_overrides"
                | "intensive_schedules"
                | "schedule_overrides"
                | "session_records"
                | "subscriptions"
                | "scheduled_tasks"
        )
    }

    /// Test shorthand for an unchecked user write; production writers pass
    /// the revision they read to `put_user_record_checked`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn put_user_record(&self, table: &str, value: Value) -> Result<Value, DataError> {
        self.put_user_record_checked(table, value, WorkspaceChangeSource::UserIntent, None)
    }

    /// User-owned records are changed one row at a time. The database owns
    /// IDs and revisions; callers cannot accidentally roll them backwards.
    pub fn put_user_record_checked(
        &self,
        table: &str,
        value: Value,
        source: WorkspaceChangeSource,
        expected_rev: Option<u64>,
    ) -> Result<Value, DataError> {
        self.write(Some(source), |transaction| {
            put_user_record_in_transaction(
                transaction,
                &self.connections.document,
                table,
                value,
                source.actor(),
                expected_rev,
            )
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn delete_user_record(&self, table: &str, id: &str) -> Result<bool, DataError> {
        self.delete_user_record_checked(table, id, None)
    }

    /// A user delete, as a test stands in for one racing background work.
    #[cfg(any(test, feature = "test-support"))]
    pub fn delete_user_record_checked(
        &self,
        table: &str,
        id: &str,
        expected_rev: Option<u64>,
    ) -> Result<bool, DataError> {
        let source = WorkspaceChangeSource::UserIntent;
        self.write(Some(source), |transaction| {
            delete_user_record_in_transaction(
                transaction,
                &self.connections.document,
                table,
                id,
                source.actor(),
                expected_rev,
            )
            .map(|deleted| deleted.is_some())
        })
    }

    pub fn user_rows(&self, table: &str) -> Result<Vec<Value>, DataError> {
        if !Self::user_table(table) {
            return Err("table is not user-owned".into());
        }
        read_rows(&*self.open()?, table)
    }

    /// One field of this device's preferences, for a shell that acts on it
    /// outside a window query (the close prompt, the tray's language).
    pub fn device_preference(&self, pointer: &str) -> Result<Option<Value>, DataError> {
        let connection = self.open()?;
        Ok(read_setting(&connection, "devicePreferences")?
            .and_then(|value| value.pointer(pointer).cloned()))
    }

    /// What `site`'s pages take: this device's styles switch for the site,
    /// off by default, and the CSS and script the person saved in the place
    /// of the app's, empty while it is off or they kept the app's. A site
    /// the app has no look for (`app_rules::school::styles`) has no switch.
    pub fn school_page_customization(
        &self,
        site: SchoolSite,
    ) -> Result<app_rules::school::styles::SchoolPageCustomization, DataError> {
        let Some(key) = settings_key(site) else {
            return Ok(Default::default());
        };
        let connection = self.open()?;
        let on = read_setting(&connection, "devicePreferences")?
            .and_then(|value| value.pointer(&format!("/siteConsents/{key}"))?.as_bool())
            == Some(true);
        let preset = of_site(site);
        let text = |field: &str, preset: &str| -> Result<String, DataError> {
            if !on {
                return Ok(String::new());
            }
            let row = format!("preference.siteStyle.{key}.{field}");
            Ok(read_setting(&connection, &row)?
                .map(|own| updated(&own, preset).text)
                .unwrap_or_default())
        };
        Ok(app_rules::school::styles::SchoolPageCustomization {
            css: text("css", preset.map_or("", |preset| preset.css))?,
            javascript: text("js", preset.map_or("", |preset| preset.js))?,
            styles: Some(on),
        })
    }

    /// The LMS course of the assignment or quiz `cmid`, when one is stored.
    pub fn lms_course_of(&self, cmid: u64) -> Result<Option<u64>, DataError> {
        let course: Option<Option<u64>> = self
            .open()?
            .query_row(
                "SELECT lms_course_id FROM assignments WHERE lms_cmid=?1 AND missing_since IS NULL",
                [cmid],
                |row| row.get(0),
            )
            .optional()?;
        Ok(course.flatten())
    }

    pub fn agent_access_enabled(&self) -> Result<bool, DataError> {
        agent_access_enabled_in(&*self.open()?)
    }

    /// Whether agents may write to the LMS, read at each write.
    #[cfg(feature = "agent")]
    pub fn lms_writes_enabled(&self) -> Result<bool, DataError> {
        lms_writes_enabled_in(&*self.open()?)
    }

    /// One agent tool's writes, on the same rules and commit path as user
    /// intents. `action` reads the fields `reads` feed as of the write lock,
    /// not a preflight read; each row's revision is checked under that lock.
    #[cfg(feature = "agent")]
    pub fn agent_write<T>(
        &self,
        reads: &[WorkspaceChange],
        action: impl FnOnce(&WorkspaceWrite<'_, '_>, &Value) -> Result<T, DataError>,
    ) -> Result<T, AgentWriteError> {
        self.agent_commit(reads, |write, current, _| action(write, current))
            .map(|(written, _)| written)
    }

    /// `agent_write` with the school data an intent decides with; also answers
    /// whether the commit changed anything.
    #[cfg(feature = "agent")]
    pub fn agent_commit<T>(
        &self,
        reads: &[WorkspaceChange],
        action: impl FnOnce(
            &WorkspaceWrite<'_, '_>,
            &Value,
            &app_rules::schedule::school_reads::SchoolReads,
        ) -> Result<T, DataError>,
    ) -> Result<(T, bool), AgentWriteError> {
        let disabled = std::cell::Cell::new(false);
        let written =
            self.workspace_write(WorkspaceChangeSource::Mcp, reads, |write, current, school| {
                if !agent_access_enabled_in(write.transaction)? {
                    disabled.set(true);
                    return Err(DataError::InvalidInput("agent access is off".into()));
                }
                action(write, current, school)
            });
        match written {
            Err(_) if disabled.get() => Err(AgentWriteError::Disabled),
            written => {
                let (written, _, tables) = written?;
                Ok((written, !tables.is_empty()))
            }
        }
    }

    /// Saves one workspace setting as a user write, under the same key
    /// allowlist and validation as a workspace intent.
    pub fn put_workspace_setting(&self, key: &str, value: Value) -> Result<(), DataError> {
        let source = WorkspaceChangeSource::UserIntent;
        self.write(Some(source), |transaction| {
            WorkspaceWrite {
                cache: &self.connections.document,
                transaction,
                actor: source.actor(),
            }
            .save_setting(key, &value)
        })
    }

    #[cfg(any(test, feature = "test-support", feature = "agent"))]
    pub fn table_rows(&self, table: &str) -> Result<Vec<Value>, DataError> {
        const READABLE: &[&str] = &[
            "registrations",
            "registration_states",
            "grades",
            "requirement_progress",
            "lms_courses",
            "lms_items",
            "assignments",
            "gpa_summary",
            "gpa_by_term",
            "recommended_courses",
        ];
        if !READABLE.contains(&table) {
            return Err("table is not available to agent access".into());
        }
        let connection = self.open()?;
        read_visible_rows(&connection, table)
    }

    #[cfg(any(test, feature = "test-support"))]
    /// Freshness of every key of `dataset`, or of all datasets
    /// (`crate::store::sync_state::list`): the only record of when data was read.
    pub fn freshness(
        &self,
        dataset: Option<app_rules::freshness::Dataset>,
    ) -> Result<Vec<app_rules::freshness::KeyState>, DataError> {
        crate::store::sync_state::list(&*self.open()?, dataset)
    }

    /// A read-write connection to the store, for tests that seed or inspect
    /// rows directly. Its commits do not move table versions: a cached view
    /// does not hear them.
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::unwrap_used)]
    pub fn test_connection(&self) -> Connection {
        Connection::open(&self.connections.path).unwrap()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn directory(&self) -> &std::path::Path {
        self.paths().root()
    }
}

#[cfg(test)]
#[path = "../tests/data.rs"]
mod tests;

#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/assignments.rs"]
pub mod assignments;
