//! The document a backup, a cloud copy and a restore share: the person's own
//! records and settings, and never a school cache.
use crate::error::RuleError;
use crate::workspace::checks::validate_user_record;
use crate::workspace::records::{array, string_field, text, updated_at};
use crate::workspace::settings::{legacy_preference_rows, synced_preference, validate_setting};
use crate::workspace::versions::{row_version, setting_version};
use chrono::DateTime;
use serde_json::{json, Value};
use std::collections::HashSet;

/// Local backup payload. School/reference caches are intentionally absent:
/// they can be fetched again and must never become user-owned by export.
pub const USER_BACKUP_TABLES: &[&str] = &[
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
    "session_records",
];

/// The settings a backup and cloud sync carry: the synced preferences, one
/// record each, and the person's academic setup.
pub fn is_backup_setting(key: &str) -> bool {
    matches!(key, "academicProfile" | "terms" | "classGroups") || synced_preference(key).is_some()
}

/// Where a backup keeps the records its writer could not read, field by field as
/// the document has them: one a newer version wrote has no row to export, and
/// its table may be unknown.
pub const UNREAD: &str = "unread";

const BACKUP_KIND: &str = "IsctCompanion.local-backup";

/// Schema 12 requires `unread` so an importer cannot mistake records it
/// skipped for deletions. Schema 11 is the first with Automerge cloud sync.
/// Schema 10 carries the person's class-session changes as
/// `session_records` (slotledger `8g36vg`); the session rows of
/// `schedule_overrides` in an older copy are converted after it is merged.
/// Schema 9 records a published course by its formal id; schemas 6 through
/// 8 used external keys, which are resolved while importing.
pub const BACKUP_SCHEMA_VERSION: u64 = 12;
/// The first schema with `session_records`.
const SESSION_RECORDS_FROM: u64 = 10;

pub const MIN_BACKUP_SCHEMA_VERSION: u64 = 6;

/// The envelope of a local JSON backup.
pub fn backup_document(exported_at: Value, tables: Value) -> Value {
    json!({
        "schemaVersion": BACKUP_SCHEMA_VERSION,
        "exportedAt": exported_at,
        "kind": BACKUP_KIND,
        "deviceId": "local-backup",
        "tables": tables,
        (UNREAD): []
    })
}

/// Checks a local backup document before anything is restored from it. The
/// kind and schema come first so an old or foreign file is reported as such
/// rather than by whichever field it happens to fail on.
pub fn parse_import(document: &str) -> Result<Value, RuleError> {
    let parsed: Value = serde_json::from_str(document)
        .map_err(|_| RuleError::from("the file is not valid JSON".to_string()))?;
    if parsed.get("kind").and_then(Value::as_str) != Some(BACKUP_KIND) {
        return Err("the file is not an IsctCompanion backup".into());
    }
    match parsed.get("schemaVersion") {
        Some(version)
            if version
                .as_u64()
                .is_some_and(|version| (MIN_BACKUP_SCHEMA_VERSION..=BACKUP_SCHEMA_VERSION).contains(&version)) => {}
        Some(version) => {
            return Err(RuleError::compatibility(format!(
                "the backup uses schema version {version}; this app reads versions {MIN_BACKUP_SCHEMA_VERSION} through {BACKUP_SCHEMA_VERSION}"
            )))
        }
        None => return Err("the backup has no schema version".into()),
    }
    let exported_at = string_field(&parsed, "exportedAt")?;
    DateTime::parse_from_rfc3339(exported_at)
        .map_err(|_| RuleError::from("import exportedAt must be RFC 3339".to_string()))?;
    let tables = parsed
        .get("tables")
        .and_then(Value::as_object)
        .ok_or_else(|| "import tables must be an object".to_string())?;
    let schema = parsed["schemaVersion"].as_u64().unwrap_or_default();
    if schema >= 12 && !parsed[UNREAD].is_array() {
        return Err(RuleError::compatibility("import unread must be an array"));
    }
    let required: HashSet<_> = USER_BACKUP_TABLES
        .iter()
        .copied()
        .filter(|table| *table != "session_records" || schema >= SESSION_RECORDS_FROM)
        .chain(["settings"])
        .collect();
    for table in &required {
        if !tables.get(*table).is_some_and(Value::is_array) {
            return Err(RuleError::compatibility(format!("import table {table} must be an array")));
        }
    }
    for (name, rows) in tables {
        // Older files included local-only data. In the document era an
        // unrecognized table or preference may contain edits from a newer app.
        if schema >= 11 && name != "settings" && !USER_BACKUP_TABLES.contains(&name.as_str()) {
            return Err(RuleError::compatibility(format!("unsupported backup table {name}")));
        }
        let rows = rows
            .as_array()
            .ok_or_else(|| format!("import table {name} must be an array"))?;
        for row in rows {
            if name == "settings" {
                let key = string_field(row, "key")?;
                if schema >= 11 && !is_backup_setting(key) {
                    return Err(RuleError::compatibility(format!(
                        "unsupported backup setting {key}"
                    )));
                }
                setting_version(row)?;
            } else {
                string_field(row, "id")?;
                if matches!(name.as_str(), "course_overrides" | "assignment_marks") {
                    updated_at(row)?;
                }
                row_version(row)?;
            }
        }
    }

    Ok(parsed)
}

/// The synced settings of a copy by key, those of the releases that kept every
/// preference in one row included.
pub(crate) fn setting_rows(copy: &Value) -> impl Iterator<Item = (String, Value)> + '_ {
    array(&copy["tables"], "settings").iter().flat_map(|row| {
        let own = text(row, "key").filter(|key| is_backup_setting(key));
        let own = own.map(|key| (key.to_owned(), row.clone()));
        let bundled = legacy_preference_rows(row)
            .filter_map(|row| Some((text(&row, "key")?.to_owned(), row)));
        own.into_iter().chain(bundled)
    })
}

pub fn validate_sync_document(document: &Value) -> Result<(), RuleError> {
    parse_import(&document.to_string())?;
    for table in USER_BACKUP_TABLES {
        for row in document["tables"][table].as_array().into_iter().flatten() {
            validate_user_record(table, row)?;
        }
    }
    for (key, row) in setting_rows(document) {
        validate_setting(&key, &row["value"])?;
    }
    Ok(())
}
