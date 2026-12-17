mod backup_store;
#[cfg(feature = "campus-map")]
mod campus_map_store;
pub(crate) mod catalog_drafts;
mod catalog_store;
mod changes;
mod connection;
pub(crate) mod course_keys;
mod course_merge;
pub(crate) mod course_rooms;
pub(crate) use course_merge::lms_terms;
mod defaults;
mod edit_history;
mod lms_store;
pub(crate) mod lms_visibility;
mod overlays;
mod record_fields;
mod records;
mod reset_store;
mod restore_preview;
mod room_table_store;
mod schedule_overrides;
mod school_projection;
mod settings;
mod views;

#[cfg(feature = "campus-map")]
pub(crate) use campus_map_store::{campus_map_units, put_campus_map};
pub(crate) use catalog_store::known_course_files;
pub(crate) use course_keys::settle as settle_courses;
pub(crate) use defaults::current_term_for;
pub use defaults::initial_workspace;
use defaults::*;
use records::*;
pub(crate) use records::{lms_course_code, offering_course_id, resolve_course_id};
pub(crate) use room_table_store::{put_room_table, room_table_rooms};
use settings::*;
pub(crate) use settings::{apply_form_edit, apply_preferences};

pub(crate) mod cloud_merge;
mod error;
pub mod migrations;
pub(crate) mod root;
pub mod versioned;

#[cfg(feature = "agent")]
pub(crate) use root::StoreKind;
pub(crate) use {root::StoreOpenError, root::StorePaths, root::StoreRoot};

pub(crate) use changes::CommitObserver;
pub use changes::WorkspaceChangeSource;
pub(crate) use connection::{commit_on, commit_then};
pub use error::DataError;
pub use restore_preview::{
    RestoreChanges, RestoreEffect, RestoreField, RestoreItem, RestoreSection, RestoreText,
};

use crate::contracts::{SchoolPageAvailability, SchoolPageAvailabilityState};
use chrono::{DateTime, Datelike, Utc};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, PoisonError, RwLock,
};
use uuid::Uuid;
use versioned::{content_hash, VersionedValue};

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

/// Local backup payload. School/reference caches are intentionally absent:
/// they can be fetched again and must never become user-owned by export.
pub(crate) const USER_BACKUP_TABLES: &[&str] = &[
    "manual_courses",
    "manual_memberships",
    "course_overrides",
    "plan_items",
    "personal_events",
    "calendar_exceptions",
    "assignment_marks",
    "intensive_schedules",
    "schedule_overrides",
    "subscriptions",
];

/// The settings a backup and cloud sync carry: the synced preferences, one
/// record each, and the person's academic setup.
pub(crate) fn is_backup_setting(key: &str) -> bool {
    matches!(key, "academicProfile" | "terms" | "classGroups")
        || settings::synced_preference(key).is_some()
}
const BACKUP_KIND: &str = "IsctCompanion.local-backup";
/// Schema 9 records a published course by its formal id; schemas 6 through
/// 8 used external keys, which are resolved while importing.
pub(crate) const BACKUP_SCHEMA_VERSION: u64 = 9;
pub(crate) const MIN_BACKUP_SCHEMA_VERSION: u64 = 6;

/// The one document shape for exports, cloud copies and restores.
pub(crate) fn backup_document(exported_at: Value, tables: Value) -> Value {
    json!({
        "schemaVersion": BACKUP_SCHEMA_VERSION,
        "exportedAt": exported_at,
        "kind": BACKUP_KIND,
        "deviceId": "local-backup",
        "tables": tables
    })
}

fn merge_object(target: &mut Value, source: Value) {
    let (Some(target), Value::Object(source)) = (target.as_object_mut(), source) else {
        return;
    };
    for (key, value) in source {
        if value.is_null() {
            continue;
        }
        if value.is_object() && target.get(&key).is_some_and(Value::is_object) {
            if let Some(target_value) = target.get_mut(&key) {
                merge_object(target_value, value);
            }
        } else {
            target.insert(key, value);
        }
    }
}

/// Optional contract fields are omitted on the wire. The two model fields
/// whose absence has domain meaning remain explicitly nullable.
fn normalize_optional_nulls(value: &mut Value) {
    match value {
        Value::Object(object) => {
            object.retain(|key, child| {
                if child.is_null() {
                    return matches!(key.as_str(), "dueAt" | "periods");
                }
                normalize_optional_nulls(child);
                true
            });
        }
        Value::Array(values) => values.iter_mut().for_each(normalize_optional_nulls),
        _ => {}
    }
}

/// Checks a local backup document before anything is restored from it. The
/// kind and schema come first so an old or foreign file is reported as such
/// rather than by whichever field it happens to fail on.
pub fn parse_import(document: &str) -> Result<Value, DataError> {
    let parsed: Value = serde_json::from_str(document)
        .map_err(|_| DataError::from("the file is not valid JSON".to_string()))?;
    if parsed.get("kind").and_then(Value::as_str) != Some(BACKUP_KIND) {
        return Err("the file is not an IsctCompanion backup".into());
    }
    match parsed.get("schemaVersion") {
        Some(version)
            if version
                .as_u64()
                .is_some_and(|version| (MIN_BACKUP_SCHEMA_VERSION..=BACKUP_SCHEMA_VERSION).contains(&version)) => {}
        Some(version) => {
            return Err(DataError::compatibility(format!(
                "the backup uses schema version {version}; this app reads versions {MIN_BACKUP_SCHEMA_VERSION} through {BACKUP_SCHEMA_VERSION}"
            )))
        }
        None => return Err("the backup has no schema version".into()),
    }
    let exported_at = string_field(&parsed, "exportedAt")?;
    DateTime::parse_from_rfc3339(exported_at)
        .map_err(|_| DataError::from("import exportedAt must be RFC 3339".to_string()))?;
    let tables = parsed
        .get("tables")
        .and_then(Value::as_object)
        .ok_or_else(|| "import tables must be an object".to_string())?;
    let required: HashSet<_> = USER_BACKUP_TABLES
        .iter()
        .copied()
        .chain(["settings"])
        .collect();
    for table in &required {
        if !tables.get(*table).is_some_and(Value::is_array) {
            return Err(DataError::compatibility(format!(
                "import table {table} must be an array"
            )));
        }
    }
    for (name, rows) in tables {
        let rows = rows
            .as_array()
            .ok_or_else(|| format!("import table {name} must be an array"))?;
        for row in rows {
            if name == "settings" {
                string_field(row, "key")?;
                setting_version(row)?;
            } else {
                string_field(row, "id")?;
                if matches!(name.as_str(), "course_overrides" | "assignment_marks") {
                    overlays::updated_at(row)?;
                }
                row_version(row)?;
            }
        }
    }

    Ok(parsed)
}

pub(crate) fn validate_sync_document(document: &Value) -> Result<(), DataError> {
    parse_import(&document.to_string())?;
    for table in USER_BACKUP_TABLES {
        for row in document["tables"][table].as_array().into_iter().flatten() {
            validate_user_record(table, row)?;
        }
    }
    Ok(())
}

/// A stored row, deleted ones included, with its revision.
struct StoredRow {
    value: Value,
    rev: u64,
}

impl StoredRow {
    fn read(
        transaction: &rusqlite::Transaction<'_>,
        table: &str,
        id: &str,
    ) -> Result<Option<Self>, DataError> {
        let stored: Option<(String, u64)> = transaction
            .query_row(
                &format!("SELECT value, rev FROM {table} WHERE id=?1"),
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((raw, rev)) = stored else {
            return Ok(None);
        };
        Ok(Some(Self {
            value: serde_json::from_str(&raw)?,
            rev,
        }))
    }
}

/// `read` is the row `value` was made from, when the caller read it already
/// in this transaction.
fn put_user_record_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    mut value: Value,
    actor: &str,
    expected_rev: Option<u64>,
    read: Option<StoredRow>,
) -> Result<Value, DataError> {
    if !DataStore::user_table(table) {
        return Err("table is not user-owned".into());
    }
    let catalog_description = table == "manual_courses" && catalog_drafts::is_description(&value);
    let offering_key = (table == "manual_courses" && !catalog_description)
        .then(|| catalog_drafts::offering_key(&value))
        .flatten();
    let object = value
        .as_object_mut()
        .ok_or_else(|| "record must be an object".to_string())?;
    object.remove("editVersion");
    object.remove("overlayId");
    object.remove(edit_history::HISTORY);
    if let Some(key) = offering_key {
        let own = object
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty());
        let id = course_keys::resolve_or(transaction, &[key], own)?;
        object.insert("id".into(), id.into());
    }
    let requested_id = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let target_key = object
        .get("targetKey")
        .and_then(Value::as_str)
        .map(str::to_string);
    let overlay_id = if table == "schedule_overrides" && requested_id.is_none() {
        target_key
            .as_deref()
            .map(|target_key| schedule_overrides::effective_id(transaction, target_key))
            .transpose()?
            .flatten()
    } else {
        None
    };
    let id = requested_id
        .or(overlay_id)
        .unwrap_or_else(|| Uuid::now_v7().to_string());
    if table == "manual_courses" && !catalog_description {
        // Known everywhere by its own id (`course_keys`).
        course_keys::resolve_or(transaction, &[course_keys::manual_key(&id)], Some(&id))?;
    }
    // A manual course may be kept under another id than the one it came with.
    let stored = match read.filter(|row| row.value["id"] == id.as_str()) {
        Some(row) => Some(row),
        None => StoredRow::read(transaction, table, &id)?,
    };
    let (previous, actual) = stored.map_or((None, 0), |row| (Some(row.value), row.rev));
    if let Some(expected) = expected_rev.filter(|rev| *rev != actual) {
        return Err(DataError::conflict(format!(
            "revision conflict: {table}/{id} expected {expected}, actual {actual}"
        )));
    }
    object.insert("id".into(), Value::String(id.clone()));
    object.insert("rev".into(), Value::from(actual + 1));
    let updated_at = match (&previous, table) {
        (Some(old), "course_overrides" | "assignment_marks") => overlays::edited_after(old)?,
        _ => now(),
    };
    object.insert("updatedAt".into(), Value::String(updated_at));
    object.insert(
        "updatedBy".into(),
        read_setting(transaction, "deviceId")?.unwrap_or_else(|| Value::String(actor.to_string())),
    );
    object.entry("source").or_insert_with(|| {
        let provider = if table == "plan_items" && actor == WorkspaceChangeSource::Mcp.actor() {
            "mcp"
        } else {
            "manual"
        };
        json!({"provider":provider})
    });
    object.remove("deletedAt");
    normalize_optional_nulls(&mut value);
    let mut value = current_shape(table, value)?;
    validate_local_record(table, &value)?;
    if let Some(old) = previous
        .as_ref()
        .filter(|old| cloud_merge::same_content(old, &value))
    {
        return Ok(old.clone());
    }
    record_edit(table, previous.as_ref(), &mut value);
    upsert_row(transaction, table, &value, true)?;
    Ok(value)
}

/// Records which fields an edit changed, for the tables that sync.
fn record_edit(table: &str, previous: Option<&Value>, next: &mut Value) {
    if USER_BACKUP_TABLES.contains(&table) {
        edit_history::record(table, previous, next);
    }
}

fn delete_user_record_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    id: &str,
    actor: &str,
    expected_rev: Option<u64>,
) -> Result<Option<Value>, DataError> {
    if !DataStore::user_table(table) {
        return Err("table is not user-owned".into());
    }
    let raw: Option<(String, i64)> = transaction
        .query_row(
            &format!("SELECT value, rev FROM {table} WHERE id=?1"),
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(DataError::from)?;
    let Some((raw, revision)) = raw else {
        if let Some(expected) = expected_rev.filter(|expected| *expected != 0) {
            return Err(DataError::conflict(format!(
                "revision conflict: {table}/{id} expected {expected}, actual 0"
            )));
        }
        return Ok(None);
    };
    if let Some(expected) = expected_rev.filter(|expected| *expected != revision as u64) {
        return Err(DataError::conflict(format!(
            "revision conflict: {table}/{id} expected {expected}, actual {revision}"
        )));
    }
    let previous: Value = serde_json::from_str(&raw)
        .map_err(|_| DataError::storage(format!("{table} contains invalid JSON")))?;
    let mut value = previous.clone();
    let timestamp = now();
    let object = value
        .as_object_mut()
        .ok_or_else(|| DataError::storage(format!("{table} contains a non-object record")))?;
    object.insert("rev".into(), Value::from(revision + 1));
    object.insert("updatedAt".into(), Value::String(timestamp.clone()));
    object.insert(
        "updatedBy".into(),
        read_setting(transaction, "deviceId")?.unwrap_or_else(|| Value::String(actor.to_string())),
    );
    object.insert("deletedAt".into(), Value::String(timestamp));
    record_edit(table, Some(&previous), &mut value);
    upsert_row(transaction, table, &value, true)?;
    Ok(Some(value))
}

#[cfg(feature = "agent")]
pub(crate) enum AgentWriteError {
    Disabled,
    Data(DataError),
}

#[cfg(feature = "agent")]
impl From<DataError> for AgentWriteError {
    fn from(error: DataError) -> Self {
        Self::Data(error)
    }
}

/// Narrow database capabilities used by the workspace domain rules, for user
/// intents and agent tools alike. The rules own policy; this type only
/// provides revision-checked persistence inside one IMMEDIATE transaction.
pub(crate) struct WorkspaceWrite<'transaction, 'connection> {
    transaction: &'transaction rusqlite::Transaction<'connection>,
    actor: &'static str,
}

impl WorkspaceWrite<'_, '_> {
    /// The internal course id of a catalog offering (`course_keys`).
    pub(crate) fn offering_course_id(
        &self,
        academic_year: i32,
        offering_id: &str,
    ) -> Result<String, DataError> {
        offering_course_id(self.transaction, academic_year, offering_id)
    }

    pub(crate) fn put(
        &self,
        table: &str,
        value: Value,
        expected_rev: Option<u64>,
    ) -> Result<Value, DataError> {
        put_user_record_in_transaction(
            self.transaction,
            table,
            value,
            self.actor,
            expected_rev,
            None,
        )
    }

    /// Writes only `changes` to the stored row `id`, whose other fields stay
    /// as stored; a null clears its field. A row that is deleted or missing
    /// starts empty.
    pub(crate) fn patch<K: Into<String>>(
        &self,
        table: &str,
        id: &str,
        changes: impl IntoIterator<Item = (K, Value)>,
    ) -> Result<Value, DataError> {
        if !DataStore::user_table(table) {
            return Err("table is not user-owned".into());
        }
        let stored = StoredRow::read(self.transaction, table, id)?;
        let mut row = stored
            .as_ref()
            .filter(|stored| stored.value["deletedAt"].is_null())
            .map_or_else(|| json!({ "id": id }), |stored| stored.value.clone());
        for (key, value) in changes {
            row[key.into()] = value;
        }
        put_user_record_in_transaction(self.transaction, table, row, self.actor, None, stored)
    }

    pub(crate) fn delete(
        &self,
        table: &str,
        id: &str,
        expected_rev: Option<u64>,
    ) -> Result<Option<Value>, DataError> {
        delete_user_record_in_transaction(self.transaction, table, id, self.actor, expected_rev)
    }

    /// Every stored row of a user table, deleted ones included.
    pub(crate) fn rows(&self, table: &str) -> Result<Vec<Value>, DataError> {
        if !DataStore::user_table(table) {
            return Err("table is not user-owned".into());
        }
        read_rows(self.transaction, table)
    }

    pub(crate) fn dismiss_announcement(&self, id: &str) -> Result<(), DataError> {
        let key = crate::announcements::DISMISSED;
        let current = read_setting(self.transaction, key)?.unwrap_or(Value::Null);
        if let Some(dismissed) =
            crate::announcements::dismissing(self.transaction, &current, id, crate::clock::now())?
        {
            self.save_setting(key, &dismissed)?;
        }
        Ok(())
    }

    pub(crate) fn catalog_row(&self, id: &str) -> Result<Option<Value>, DataError> {
        catalog_offering_in(self.transaction, id)
    }

    pub(crate) fn save_setting(&self, key: &str, value: &Value) -> Result<(), DataError> {
        if !matches!(
            key,
            "selectedTerm"
                | "terms"
                | "academicProfile"
                | "classGroups"
                | "devicePreferences"
                | "cloud"
                | "importStatus"
                | "recentSeen"
                | crate::announcements::DISMISSED
                | "syncStatus"
                | "logs"
        ) && settings::synced_preference(key).is_none()
        {
            return Err("setting key is not writable".into());
        }
        let retired;
        let value = if key == "cloud" {
            retired = settings::retire_providers(value);
            &retired
        } else {
            value
        };
        validate_setting(key, value)?;
        let actor = read_setting(self.transaction, "deviceId")?
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| self.actor.to_string());
        save_setting(self.transaction, key, value, &actor).map(|_| ())
    }

    pub(crate) fn save_settings(&self, settings: &Value) -> Result<(), DataError> {
        validate_settings(settings)?;
        let (synced, device, cloud) = settings_parts(settings);
        // Only a preference that changed gets a new revision: an unchanged
        // one must not outrank another device's edit of it in a merge.
        let defaults = empty_workspace();
        for (key, pointer, value) in synced {
            let stored = read_setting(self.transaction, key)?.unwrap_or_else(|| {
                defaults["settings"]
                    .pointer(pointer)
                    .cloned()
                    .unwrap_or(Value::Null)
            });
            if value != stored {
                self.save_setting(key, &value)?;
            }
        }
        self.save_setting("devicePreferences", &device)?;
        self.save_setting("cloud", &cloud)
    }
}

#[cfg(feature = "agent")]
/// Every live catalog row.
fn catalog_list(connection: &Connection) -> Result<Vec<Value>, DataError> {
    let mut statement = connection
        .prepare(
            "SELECT value FROM offerings
             WHERE deleted_at IS NULL AND missing_since IS NULL
             ORDER BY 1",
        )
        .map_err(DataError::from)?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(DataError::from)?
        .map(|row| {
            serde_json::from_str(&row.map_err(DataError::from)?)
                .map_err(|_| DataError::storage("catalog row contains invalid JSON"))
        })
        .collect();
    rows
}

fn catalog_offering_in(connection: &Connection, id: &str) -> Result<Option<Value>, DataError> {
    let raw: Option<String> = connection
        .query_row(
            "SELECT value FROM offerings
             WHERE id=?1 AND deleted_at IS NULL AND missing_since IS NULL",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(DataError::from)?;
    raw.map(|raw| {
        serde_json::from_str(&raw).map_err(|_| DataError::storage("offering contains invalid JSON"))
    })
    .transpose()
}

/// "Allow AI agents to write to LMS": off unless agent access itself is on.
#[cfg(feature = "agent")]
fn lms_writes_enabled_in(connection: &Connection) -> Result<bool, DataError> {
    Ok(
        read_setting(connection, "devicePreferences")?.is_some_and(|value| {
            value.pointer("/agentAccess/enabled") == Some(&Value::Bool(true))
                && value.pointer("/agentAccess/lmsWrites") == Some(&Value::Bool(true))
        }),
    )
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

/// Device identity, settings and built-in tasks a new or reset database needs.
fn ensure_defaults_in(transaction: &Transaction<'_>) -> Result<(), DataError> {
    schedule_overrides::initialize_lookup(transaction)?;
    let existing_device_id = read_setting(transaction, "deviceId")?;
    let workspace = empty_workspace();
    let device_id = existing_device_id
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or(string_field(&workspace, "deviceId")?);
    if existing_device_id.is_none() {
        for key in [
            "deviceId",
            "selectedTerm",
            "terms",
            "academicProfile",
            "classGroups",
            "importStatus",
            "syncStatus",
            "logs",
        ] {
            if let Some(value) = workspace.get(key) {
                seed_setting(transaction, key, value, device_id)?;
            }
        }
        // Synced preferences start as the defaults, with no record.
        let (_, device, cloud) = settings_parts(&workspace["settings"]);
        save_setting(transaction, "devicePreferences", &device, device_id)?;
        save_setting(transaction, "cloud", &cloud, device_id)?;
    }
    settings::migrate_legacy_preferences(transaction)?;
    retire_builtin_refresh_tasks(transaction, device_id)?;
    Ok(())
}

/// The built-in reference, LMS and school refresh tasks retired: the
/// planner reads that data on its own (`crate::scheduler`). A stored one
/// would show a switch and a last run that nothing behind it changes, so it
/// is deleted, as a tombstone other devices take too.
fn retire_builtin_refresh_tasks(
    transaction: &Transaction<'_>,
    device_id: &str,
) -> Result<(), DataError> {
    for mut task in read_rows(transaction, "scheduled_tasks")? {
        let retired = matches!(
            task["action"].as_str(),
            Some("reference-refresh" | "lms-refresh" | "school-refresh")
        );
        if !retired || task["deletedAt"].is_string() {
            continue;
        }
        let now = defaults::now();
        task["rev"] = json!(task["rev"].as_u64().unwrap_or(0) + 1);
        task["updatedAt"] = json!(now);
        task["updatedBy"] = json!(device_id);
        task["deletedAt"] = json!(now);
        upsert_row(transaction, "scheduled_tasks", &task, false)?;
    }
    Ok(())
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
pub(crate) struct CommitSeq(Arc<AtomicU64>);

impl CommitSeq {
    pub(crate) fn get(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }

    /// The new sequence.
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
        store.write(None, |transaction| {
            // Rows a sync imported before every write kept these columns.
            index_overlay_columns(transaction, None)?;
            course_keys::settle(transaction)
        })?;
        Ok((store, created))
    }

    /// The data folder this store owns.
    pub(crate) fn root(&self) -> &Arc<StoreRoot> {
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

    pub(crate) fn next_announcement_boundary(
        &self,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<Option<chrono::DateTime<chrono::Utc>>, DataError> {
        let connection = self.open()?;
        let feed = crate::announcements::stored(&connection)?;
        Ok(crate::announcements::next_boundary(&feed, now))
    }

    /// The feed did not change, but a temporal read of it did.
    pub(crate) fn announcement_boundary_reached(&self) {
        let writer = self.connections.writer();
        let tables = BTreeSet::from(["announcements".to_owned()]);
        self.committed_tables(&tables);
        let seq = self.commit_seq();
        drop(writer);
        self.observer
            .committed(WorkspaceChangeSource::Scheduler, seq, &tables);
    }

    /// Core installs the one observer every clone of this store reports to.
    pub(crate) fn observe(&self, observer: Arc<dyn CommitObserver>) {
        self.observer.set(observer);
    }

    /// The one commit path of the store, on its write connection. The
    /// operation runs inside an IMMEDIATE transaction; once it commits with
    /// changed rows, the observer hears `source` and the changed tables.
    /// `None` marks local caches the workspace hint does not cover: catalog
    /// rows, which shells query on demand, and reference cache markers. The
    /// sync engine's catalog reads commit through [`Self::catalog_write`],
    /// which tells shells the year that changed.
    pub(crate) fn write<T, E: From<DataError>>(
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
    pub(crate) fn catalog_write<T, E: From<DataError>>(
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
        let beside = crate::workspace_changes::beside_catalog(tables);
        self.observer
            .committed(WorkspaceChangeSource::ReferencePull, seq, &beside);
        Ok(value)
    }

    /// The catalog's version in this store. It moves only after a commit
    /// that changed `offerings` has landed, so a reader that reads it before
    /// the rows never stamps older rows with a newer version. Every write of
    /// the app goes through this store (one store per data folder).
    pub(crate) fn catalog_version(&self) -> u64 {
        self.catalog_version.load(Ordering::Acquire)
    }

    /// The sequence of the latest commit that changed rows (`CommitSeq`).
    pub(crate) fn commit_seq(&self) -> u64 {
        self.commit_seq.get()
    }

    /// Latest committed write affecting these read dependencies. No database read.
    pub fn read_version(&self, reads: &[crate::workspace_changes::WorkspaceChange]) -> u64 {
        let versions = self
            .table_versions
            .0
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        versions
            .iter()
            .filter_map(|(table, seq)| {
                crate::workspace_changes::table_changes(table)
                    .iter()
                    .any(|change| reads.contains(change))
                    .then_some(*seq)
            })
            .max()
            .unwrap_or(0)
    }

    /// A handle that reads `commit_seq` without holding the store.
    pub(crate) fn commit_seq_handle(&self) -> CommitSeq {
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
                | "subscriptions"
                | "scheduled_tasks"
        )
    }

    /// Test shorthand for an unchecked user write; production writers pass
    /// the revision they read to `put_user_record_checked`.
    #[cfg(test)]
    pub(crate) fn put_user_record(&self, table: &str, value: Value) -> Result<Value, DataError> {
        self.put_user_record_checked(table, value, WorkspaceChangeSource::UserIntent, None)
    }

    /// User-owned records are changed one row at a time. The database owns
    /// IDs and revisions; callers cannot accidentally roll them backwards.
    pub(crate) fn put_user_record_checked(
        &self,
        table: &str,
        value: Value,
        source: WorkspaceChangeSource,
        expected_rev: Option<u64>,
    ) -> Result<Value, DataError> {
        self.write(Some(source), |transaction| {
            put_user_record_in_transaction(
                transaction,
                table,
                value,
                source.actor(),
                expected_rev,
                None,
            )
        })
    }

    #[cfg(test)]
    pub(crate) fn delete_user_record(&self, table: &str, id: &str) -> Result<bool, DataError> {
        self.delete_user_record_checked(table, id, None)
    }

    /// A user delete, as a test stands in for one racing background work.
    #[cfg(test)]
    pub(crate) fn delete_user_record_checked(
        &self,
        table: &str,
        id: &str,
        expected_rev: Option<u64>,
    ) -> Result<bool, DataError> {
        let source = WorkspaceChangeSource::UserIntent;
        self.write(Some(source), |transaction| {
            delete_user_record_in_transaction(transaction, table, id, source.actor(), expected_rev)
                .map(|deleted| deleted.is_some())
        })
    }

    pub(crate) fn user_rows(&self, table: &str) -> Result<Vec<Value>, DataError> {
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
    /// the app has no look for (`school_browser::presets`) has no switch.
    pub fn school_page_customization(
        &self,
        site: crate::lifecycle::SchoolSite,
    ) -> Result<crate::school_browser::SchoolPageCustomization, DataError> {
        let Some(key) = crate::school_browser::presets::settings_key(site) else {
            return Ok(Default::default());
        };
        let connection = self.open()?;
        let on = read_setting(&connection, "devicePreferences")?
            .and_then(|value| value.pointer(&format!("/siteConsents/{key}"))?.as_bool())
            == Some(true);
        let preset = crate::school_browser::presets::of_site(site);
        let text = |field: &str, preset: &str| -> Result<String, DataError> {
            if !on {
                return Ok(String::new());
            }
            let row = format!("preference.siteStyle.{key}.{field}");
            Ok(read_setting(&connection, &row)?
                .map(|own| crate::school_browser::presets::updated(&own, preset).text)
                .unwrap_or_default())
        };
        Ok(crate::school_browser::SchoolPageCustomization {
            css: text("css", preset.map_or("", |preset| preset.css))?,
            javascript: text("js", preset.map_or("", |preset| preset.js))?,
            styles: Some(on),
        })
    }

    /// The LMS course of the assignment or quiz `cmid`, when one is stored.
    pub(crate) fn lms_course_of(&self, cmid: u64) -> Result<Option<u64>, DataError> {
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
    pub(crate) fn lms_writes_enabled(&self) -> Result<bool, DataError> {
        lms_writes_enabled_in(&*self.open()?)
    }

    /// One agent tool's writes, on the same rules and commit path as user
    /// intents. `action` reads the fields `reads` feed as of the write lock,
    /// not a preflight read; each row's revision is checked under that lock.
    #[cfg(feature = "agent")]
    pub(crate) fn agent_write<T>(
        &self,
        reads: &[crate::workspace_changes::WorkspaceChange],
        action: impl FnOnce(&WorkspaceWrite<'_, '_>, &Value) -> Result<T, DataError>,
    ) -> Result<T, AgentWriteError> {
        let disabled = std::cell::Cell::new(false);
        let written =
            self.workspace_write(WorkspaceChangeSource::Mcp, reads, |write, current, _| {
                if !agent_access_enabled_in(write.transaction)? {
                    disabled.set(true);
                    return Err(DataError::InvalidInput("agent access is off".into()));
                }
                action(write, current)
            });
        match written {
            Err(_) if disabled.get() => Err(AgentWriteError::Disabled),
            written => Ok(written?.0),
        }
    }

    /// Saves one workspace setting as a user write, under the same key
    /// allowlist and validation as a workspace intent.
    pub fn put_workspace_setting(&self, key: &str, value: Value) -> Result<(), DataError> {
        let source = WorkspaceChangeSource::UserIntent;
        self.write(Some(source), |transaction| {
            WorkspaceWrite {
                transaction,
                actor: source.actor(),
            }
            .save_setting(key, &value)
        })
    }

    #[cfg(any(test, feature = "agent"))]
    pub(crate) fn table_rows(&self, table: &str) -> Result<Vec<Value>, DataError> {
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

    #[cfg(test)]
    /// Freshness of every key of `dataset`, or of all datasets
    /// (`crate::sync_state::list`): the only record of when data was read.
    pub(crate) fn freshness(
        &self,
        dataset: Option<crate::sync_state::Dataset>,
    ) -> Result<Vec<crate::sync_state::KeyState>, DataError> {
        crate::sync_state::list(&*self.open()?, dataset)
    }

    /// A read-write connection to the store, for tests that seed or inspect
    /// rows directly. Its commits do not move table versions: a cached view
    /// does not hear them.
    #[cfg(test)]
    pub(crate) fn test_connection(&self) -> Connection {
        Connection::open(&self.connections.path).unwrap()
    }

    #[cfg(test)]
    pub(crate) fn directory(&self) -> &std::path::Path {
        self.paths().root()
    }
}

fn normalize_meeting_clocks(workspace: &mut Value) -> Result<(), DataError> {
    let teaching_periods = crate::schedule::teaching_periods(workspace)?;
    let Some(courses) = workspace.get_mut("courses").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    for meeting in courses
        .iter_mut()
        .filter_map(|course| course.get_mut("meetings"))
        .filter_map(Value::as_array_mut)
        .flatten()
    {
        let Some(periods) = meeting.get("periods").and_then(Value::as_array) else {
            continue;
        };
        // An empty period list is an explicit custom clock. Period-backed
        // rows are projected through the current profile table even when an
        // older generated clock is still present in storage.
        if periods.is_empty() {
            continue;
        }
        let mut periods = periods.iter().filter_map(Value::as_u64);
        let Some(first) = periods.next() else {
            continue;
        };
        let (minimum, maximum) = periods.fold((first, first), |(minimum, maximum), value| {
            (minimum.min(value), maximum.max(value))
        });
        let (Ok(minimum), Ok(maximum)) = (u8::try_from(minimum), u8::try_from(maximum)) else {
            continue;
        };
        if let Ok((start, end)) =
            crate::schedule::clock_for_periods(&teaching_periods, [minimum, maximum])
        {
            if let Some(object) = meeting.as_object_mut() {
                object.insert("startTime".into(), Value::String(start.into()));
                object.insert("endTime".into(), Value::String(end.into()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/data.rs"]
mod tests;
