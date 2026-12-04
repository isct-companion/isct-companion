mod backup_store;
#[cfg(feature = "campus-map")]
mod campus_map_store;
mod catalog_store;
mod changes;
mod connection;
pub(crate) mod course_keys;
mod course_merge;
mod defaults;
mod lms_store;
mod records;
mod reset_store;
mod school_projection;
mod settings;
mod views;

#[cfg(feature = "campus-map")]
pub(crate) use campus_map_store::{campus_map_units, put_campus_map};
pub(crate) use catalog_store::known_course_files;
pub(crate) use course_keys::settle as settle_courses;
pub use defaults::initial_workspace;
use defaults::*;
use records::*;
pub(crate) use records::{lms_course_code, offering_course_id, resolve_course_id};
use settings::*;

pub mod cloud_merge;
mod error;
pub mod migrations;
pub(crate) mod root;
pub mod versioned;

pub use root::{StoreKind, StoreOpenError, StorePaths, StoreRoot};

pub use changes::{CommitObserver, WorkspaceChangeSource};
pub(crate) use connection::{commit_on, commit_then};
pub use error::DataError;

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
    ("memberships", "memberships"),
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
    "timetable_courses",
    "memberships",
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

/// Core-owned bookkeeping that background work (scheduler, reference
/// refresh) updates inside user-owned rows. Shells never supply it, so it is
/// not part of the user-intent revision.
const BOOKKEEPING_FIELDS: &[(&str, &[&str])] = &[
    (
        "scheduled_tasks",
        &["lastOccurrenceAt", "lastRunAt", "lastResult"],
    ),
    (
        "subscriptions",
        &[
            "fetchedAt",
            "lastError",
            "indexHash",
            "remoteHash",
            "dataUrl",
            "sourceTs",
            "year",
        ],
    ),
];
pub(crate) fn bookkeeping_fields(table: &str) -> &'static [&'static str] {
    BOOKKEEPING_FIELDS
        .iter()
        .find(|(name, _)| *name == table)
        .map_or(&[], |(_, fields)| fields)
}

/// Settings rows a user intent reads as its baseline.
const INTENT_SETTINGS: &[&str] = &[
    "selectedTerm",
    "terms",
    "academicProfile",
    "classGroups",
    "settings",
    "userPreferences",
    "devicePreferences",
    "cloud",
    "importStatus",
    "recentSeen",
];

/// Fingerprint of the user-owned state intents are checked against. School
/// and reference caches and Core bookkeeping are excluded, so a background
/// ingest does not turn a person's edit into a conflict.
fn intent_revision(connection: &Connection) -> Result<String, DataError> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    for table in USER_BACKUP_TABLES.iter().chain(&["scheduled_tasks"]) {
        let bookkeeping = bookkeeping_fields(table);
        hasher.update(table.as_bytes());
        for row in read_rows(connection, table)? {
            let mut content = content_value(&row);
            if let Some(object) = content.as_object_mut() {
                // `source` is stamped on a row's first Core write; real edits
                // always change other content as well.
                for field in bookkeeping.iter().chain(&["source"]) {
                    object.remove(*field);
                }
            }
            hasher.update(serde_json::to_vec(&(content, row.get("deletedAt")))?);
        }
    }
    for key in INTENT_SETTINGS {
        let mut value = read_setting(connection, key)?.unwrap_or(Value::Null);
        if let Some(refresh) = value
            .pointer_mut("/subscriptionRefresh")
            .and_then(Value::as_object_mut)
        {
            refresh.remove("lastCheckedAt");
        }
        hasher.update(key.as_bytes());
        hasher.update(serde_json::to_vec(&value)?);
    }
    Ok(data_encoding::HEXLOWER.encode(&hasher.finalize()))
}

pub(crate) const USER_BACKUP_SETTINGS: &[&str] =
    &["userPreferences", "academicProfile", "terms", "classGroups"];
const BACKUP_KIND: &str = "IsctCompanion.local-backup";
/// 8: a course the registry knows is named by its formal id
/// (`course_keys`), which an app of version 7 would not resolve.
const BACKUP_SCHEMA_VERSION: u64 = 8;
/// Version 6 also carried local notes and restore generations. Reading it
/// ignores both, so a copy written by an earlier release still opens.
/// Versions 6 and 7 name courses by external key, which importing resolves.
const READABLE_SCHEMA_VERSIONS: &[u64] = &[6, 7, BACKUP_SCHEMA_VERSION];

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
                .is_some_and(|version| READABLE_SCHEMA_VERSIONS.contains(&version)) => {}
        Some(version) => {
            return Err(DataError::compatibility(format!(
                "the backup uses schema version {version}; this app reads version {BACKUP_SCHEMA_VERSION}"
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
                row_version(row)?;
            }
        }
    }

    Ok(parsed)
}

pub fn validate_sync_document(document: &Value) -> Result<(), DataError> {
    parse_import(&document.to_string())?;
    for table in USER_BACKUP_TABLES {
        for row in document["tables"][table].as_array().into_iter().flatten() {
            validate_user_record(table, row)?;
        }
    }
    Ok(())
}

fn put_user_record_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    mut value: Value,
    actor: &str,
    expected_rev: Option<u64>,
) -> Result<Value, DataError> {
    if !DataStore::user_table(table) {
        return Err("table is not user-owned".into());
    }
    let object = value
        .as_object_mut()
        .ok_or_else(|| "record must be an object".to_string())?;
    if table == "manual_courses" {
        let offering = object
            .get("offeringId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let year = object
            .get("termId")
            .and_then(Value::as_str)
            .and_then(|term| term.get(..4))
            .and_then(|year| year.parse::<i32>().ok());
        if let Some(key) = offering
            .zip(year)
            .and_then(|(offering, year)| course_keys::offering_key(year, &offering))
        {
            // The course its offering already names, or this record's own id.
            let own = object
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty());
            let course_id = course_keys::resolve_or(transaction, &[key], own)?;
            object.insert("id".into(), Value::String(course_id));
        }
    }
    let requested_id = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let source_key = object
        .get("sourceKey")
        .and_then(Value::as_str)
        .map(str::to_string);
    let target_key = object
        .get("targetKey")
        .and_then(Value::as_str)
        .map(str::to_string);
    let overlay_id = if matches!(table, "assignment_marks" | "course_overrides") {
        source_key
            .as_deref()
            .map(|source_key| {
                transaction
                    .query_row(
                        &format!("SELECT id FROM {table} WHERE source_key=?1"),
                        [source_key],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(DataError::from)
            })
            .transpose()?
            .flatten()
    } else if table == "schedule_overrides" {
        target_key
            .as_deref()
            .map(|target_key| {
                transaction
                    .query_row(
                        "SELECT id FROM schedule_overrides WHERE target_key=?1",
                        [target_key],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(DataError::from)
            })
            .transpose()?
            .flatten()
    } else {
        None
    };
    let id = requested_id
        .or(overlay_id)
        .unwrap_or_else(|| Uuid::now_v7().to_string());
    if table == "manual_courses" {
        // Known everywhere by its own id (`course_keys`).
        course_keys::resolve_or(transaction, &[course_keys::manual_key(&id)], Some(&id))?;
    }
    let previous: Option<(String, i64)> = transaction
        .query_row(
            &format!("SELECT value, rev FROM {table} WHERE id=?1"),
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(DataError::from)?;
    if let Some(expected) = expected_rev {
        let actual = previous.as_ref().map(|(_, rev)| *rev as u64).unwrap_or(0);
        if expected != actual {
            return Err(DataError::conflict(format!(
                "revision conflict: {table}/{id} expected {expected}, actual {actual}"
            )));
        }
    }
    let revision = previous.as_ref().map_or(1, |(_, rev)| rev + 1);
    object.insert("id".into(), Value::String(id.clone()));
    object.insert("rev".into(), Value::from(revision));
    object.insert("updatedAt".into(), Value::String(now()));
    object.insert(
        "updatedBy".into(),
        read_setting(transaction, "deviceId")?.unwrap_or_else(|| Value::String(actor.to_string())),
    );
    object
        .entry("source")
        .or_insert_with(|| json!({"provider":"manual"}));
    object.remove("deletedAt");
    if let Some(source_key) = source_key {
        if matches!(table, "assignment_marks" | "course_overrides") {
            object.insert("sourceKey".into(), Value::String(source_key));
        }
    }
    normalize_optional_nulls(&mut value);
    validate_user_record(table, &value)?;
    validate_local_record(table, &value)?;
    let unchanged = previous
        .as_ref()
        .and_then(|(raw, _)| serde_json::from_str::<Value>(raw).ok())
        .is_some_and(|old| {
            content_value(&old) == content_value(&value)
                && old.get("deletedAt") == value.get("deletedAt")
        });
    if unchanged || !upsert_row(transaction, table, &value, true)? {
        // Unchanged content keeps the stored revision; returning the
        // bumped copy would make the caller's next expected rev wrong.
        let (raw, _) = previous.ok_or_else(|| "record vanished during save".to_string())?;
        return serde_json::from_str(&raw)
            .map_err(|_| DataError::storage(format!("{table} contains invalid JSON")));
    }
    match table {
        "assignment_marks" => {
            transaction.execute(
                    "UPDATE assignment_marks SET source_key=?2,assignment_id=?3,hidden=?4,completed_at=?5 WHERE id=?1",
                    params![
                        id,
                        value.get("sourceKey").and_then(Value::as_str),
                        value.get("assignmentId").and_then(Value::as_str),
                        value.get("hidden").and_then(Value::as_bool).unwrap_or(false),
                        value.get("completedAt").and_then(Value::as_str),
                    ],
                ).map_err(DataError::from)?;
        }
        "course_overrides" => {
            transaction.execute(
                    "UPDATE course_overrides SET source_key=?2,course_id=?3,title=?4,instructor=?5,color=?6 WHERE id=?1",
                    params![
                        id,
                        value.get("sourceKey").and_then(Value::as_str),
                        value.get("courseId").and_then(Value::as_str),
                        value.get("title").and_then(Value::as_str),
                        value.get("instructor").and_then(Value::as_str),
                        value.get("color").and_then(Value::as_str),
                    ],
                ).map_err(DataError::from)?;
        }
        "schedule_overrides" => {
            transaction
                .execute(
                    "UPDATE schedule_overrides SET target_key=?2 WHERE id=?1",
                    params![id, value.get("targetKey").and_then(Value::as_str)],
                )
                .map_err(DataError::from)?;
        }
        _ => {}
    }
    Ok(value)
}

fn delete_user_record_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    id: &str,
    actor: &str,
    expected_rev: Option<u64>,
) -> Result<bool, DataError> {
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
        return Ok(false);
    };
    if let Some(expected) = expected_rev.filter(|expected| *expected != revision as u64) {
        return Err(DataError::conflict(format!(
            "revision conflict: {table}/{id} expected {expected}, actual {revision}"
        )));
    }
    let mut value: Value = serde_json::from_str(&raw)
        .map_err(|_| DataError::storage(format!("{table} contains invalid JSON")))?;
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
    upsert_row(transaction, table, &value, true)?;
    Ok(true)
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
        put_user_record_in_transaction(self.transaction, table, value, self.actor, expected_rev)
    }

    pub(crate) fn delete(
        &self,
        table: &str,
        id: &str,
        expected_rev: Option<u64>,
    ) -> Result<bool, DataError> {
        delete_user_record_in_transaction(self.transaction, table, id, self.actor, expected_rev)
    }

    /// Every stored row of a user table, deleted ones included.
    #[cfg(feature = "agent")]
    pub(crate) fn rows(&self, table: &str) -> Result<Vec<Value>, DataError> {
        if !DataStore::user_table(table) {
            return Err("table is not user-owned".into());
        }
        read_rows(self.transaction, table)
    }

    /// A detailed catalog offering; search-only rows cannot be planned.
    #[cfg(feature = "agent")]
    pub(crate) fn catalog_offering(&self, id: &str) -> Result<Option<Value>, DataError> {
        catalog_offering_in(self.transaction, id)
    }

    /// Whether a live row with this ID is stored in the given user table.
    pub(crate) fn has_user_row(&self, table: &str, id: &str) -> Result<bool, DataError> {
        if !DataStore::user_table(table) {
            return Err("table is not user-owned".into());
        }
        self.transaction
            .query_row(
                &format!("SELECT 1 FROM {table} WHERE id=?1 AND deleted_at IS NULL"),
                [id],
                |_| Ok(()),
            )
            .optional()
            .map(|row| row.is_some())
            .map_err(DataError::from)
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
                | "userPreferences"
                | "devicePreferences"
                | "cloud"
                | "importStatus"
                | "recentSeen"
                | "syncStatus"
                | "logs"
        ) {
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
        let (user, device, cloud) = settings_parts(settings);
        self.save_setting("userPreferences", &user)?;
        self.save_setting("devicePreferences", &device)?;
        self.save_setting("cloud", &cloud)
    }
}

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
    Ok(read_setting(connection, "devicePreferences")?
        .or(read_setting(connection, "settings")?)
        .is_some_and(|value| {
            value.pointer("/agentAccess/enabled") == Some(&Value::Bool(true))
                && value.pointer("/agentAccess/lmsWrites") == Some(&Value::Bool(true))
        }))
}

fn agent_access_enabled_in(connection: &Connection) -> Result<bool, DataError> {
    Ok(read_setting(connection, "devicePreferences")?
        .or(read_setting(connection, "settings")?)
        .and_then(|value| {
            value
                .pointer("/agentAccess/enabled")
                .and_then(Value::as_bool)
        })
        .unwrap_or(false))
}

/// Device identity, settings and built-in tasks a new or reset database needs.
fn ensure_defaults_in(transaction: &Transaction<'_>) -> Result<(), DataError> {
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
                save_setting(transaction, key, value, device_id)?;
            }
        }
        let (user, device, cloud) = settings_parts(&workspace["settings"]);
        save_setting(transaction, "userPreferences", &user, device_id)?;
        save_setting(transaction, "devicePreferences", &device, device_id)?;
        save_setting(transaction, "cloud", &cloud, device_id)?;
    }
    upsert_row(
        transaction,
        "scheduled_tasks",
        &reference_refresh_task(device_id),
        false,
    )?;
    upsert_row(
        transaction,
        "scheduled_tasks",
        &lms_background_refresh_task(device_id),
        false,
    )?;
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
            commit_seq: CommitSeq::default(),
            table_versions: TableVersions::default(),
        };
        store.write(None, ensure_defaults_in)?;
        // Courses the registry named since the last start take their formal
        // ids; the first start after an upgrade folds older ids too.
        store.write(None, course_keys::settle)?;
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
            self.observer.committed(source, None, seq, &tables);
        }
        Ok(value)
    }

    /// One commit to `year`'s catalog, which shells query on demand rather
    /// than through the workspace. Once it changed the year's offerings, the
    /// observer hears `catalog_changed`.
    pub(crate) fn catalog_write<T, E: From<DataError>>(
        &self,
        year: u16,
        operation: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut writer = self.connections.writer();
        let (value, tables) = commit_on(&mut writer, operation)?;
        self.committed_tables(&tables);
        drop(writer);
        if tables.contains("offerings") {
            self.observer.catalog_changed(year, self.catalog_version());
        }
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
    pub fn commit_seq(&self) -> u64 {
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
            put_user_record_in_transaction(transaction, table, value, source.actor(), expected_rev)
        })
    }

    #[cfg(test)]
    pub fn delete_user_record(&self, table: &str, id: &str) -> Result<bool, DataError> {
        self.delete_user_record_checked(table, id, None)
    }

    /// A user delete, as a test stands in for one racing background work.
    #[cfg(test)]
    pub fn delete_user_record_checked(
        &self,
        table: &str,
        id: &str,
        expected_rev: Option<u64>,
    ) -> Result<bool, DataError> {
        let source = WorkspaceChangeSource::UserIntent;
        self.write(Some(source), |transaction| {
            delete_user_record_in_transaction(transaction, table, id, source.actor(), expected_rev)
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
            .or(read_setting(&connection, "settings")?)
            .and_then(|value| value.pointer(pointer).cloned()))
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
    /// intents. Each row's revision is checked under this IMMEDIATE lock, and
    /// `action` reads the workspace as of that lock, not a preflight read.
    #[cfg(feature = "agent")]
    pub(crate) fn agent_write<T>(
        &self,
        action: impl FnOnce(&WorkspaceWrite<'_, '_>, &Value) -> Result<T, DataError>,
    ) -> Result<T, AgentWriteError> {
        let source = WorkspaceChangeSource::Mcp;
        self.write(Some(source), |transaction| {
            if !agent_access_enabled_in(transaction)? {
                return Err(AgentWriteError::Disabled);
            }
            let current = Self::whole_view_from(transaction)?;
            let write = WorkspaceWrite {
                transaction,
                actor: source.actor(),
            };
            Ok(action(&write, &current)?)
        })
    }

    /// Patch only the poll clock under the same SQL lock as local preferences.
    pub fn record_reference_poll(&self) -> Result<(), DataError> {
        self.write(Some(WorkspaceChangeSource::ReferencePoll), |transaction| {
            let key = if read_setting(transaction, "devicePreferences")?.is_some() {
                "devicePreferences"
            } else {
                "settings"
            };
            let mut settings = read_setting(transaction, key)?.unwrap_or_else(|| json!({}));
            let refresh = settings
                .as_object_mut()
                .ok_or("settings must be an object")?
                .entry("subscriptionRefresh")
                .or_insert_with(|| json!({"frequency":"daily","allowCellular":false}));
            refresh
                .as_object_mut()
                .ok_or("subscription refresh must be an object")?
                .insert("lastCheckedAt".into(), json!(now()));
            save_setting(transaction, key, &settings, "pull-coordinator").map(|_| ())
        })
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

    /// Freshness of every key of `dataset`, or of all datasets
    /// (`crate::sync_state::list`): the only record of when data was read.
    pub fn freshness(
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
