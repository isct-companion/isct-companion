//! Pure, platform-independent last-writer-wins merge for user-owned records.
use super::DataError;
use serde_json::Value;
use std::{cmp::Ordering, collections::BTreeMap};

fn time(row: &Value) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    ["updatedAt", "deletedAt"]
        .iter()
        .filter_map(|key| {
            row.get(key)
                .and_then(Value::as_str)
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        })
        .max()
}

pub fn compare(a: &Value, b: &Value) -> Ordering {
    // Revisions advance from the imported record, so a subsequent edit still
    // wins if the device clock moved backwards. Concurrent equal revisions
    // use timestamps and a deterministic actor tie-break.
    a["rev"]
        .as_u64()
        .unwrap_or(0)
        .cmp(&b["rev"].as_u64().unwrap_or(0))
        .then_with(|| time(a).cmp(&time(b)))
        .then_with(|| {
            a["updatedBy"]
                .as_str()
                .unwrap_or("")
                .cmp(b["updatedBy"].as_str().unwrap_or(""))
        })
        // One edit read by a device of cloud format 2 names its course by
        // external key, one written since by a formal id: the formal copy
        // wins, so the first upgraded device converts the cloud copy.
        .then_with(|| formal_reference(a).cmp(&formal_reference(b)))
        // Malformed/legacy clocks can collide even on one device. A canonical
        // payload tie-break keeps the operation commutative in that case too.
        .then_with(|| a.to_string().cmp(&b.to_string()))
}

/// Whether a record names its course by a formal id (`course_keys`).
fn formal_reference(row: &Value) -> bool {
    row.get("courseId")
        .and_then(Value::as_str)
        .is_some_and(crate::data::course_keys::is_formal)
}

pub(super) fn document_rows<'a>(doc: &'a Value, table: &str) -> &'a [Value] {
    doc["tables"][table]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn rows(a: &Value, b: &Value, table: &str, key: &str) -> Value {
    let mut records = BTreeMap::<String, Value>::new();
    let left = document_rows(a, table);
    let right = document_rows(b, table);
    for row in left.iter().chain(right) {
        let Some(id) = row[key].as_str() else {
            continue;
        };
        if records.get(id).is_none_or(|old| compare(row, old).is_gt()) {
            records.insert(id.into(), row.clone());
        }
    }
    Value::Array(records.into_values().collect())
}

/// The content fingerprint of a document. Only records count: the export time
/// of two otherwise equal snapshots must not make them different versions.
pub fn version(document: &Value) -> Result<String, DataError> {
    let normalized = merge(document, document);
    crate::data::versioned::content_hash(&normalized["tables"]).map(|hash| format!("v1-{hash}"))
}

/// Every copy, from any device and after any restore, merges record by
/// record. A restore writes newer revisions, so nothing needs to be replaced
/// wholesale (slotledger approach/cloud-recovery-retention).
pub fn merge(a: &Value, b: &Value) -> Value {
    let mut tables = serde_json::Map::new();
    // This whitelist is also used by backup/import: device state and school
    // caches cannot enter sync even through an older or foreign cloud copy.
    for table in crate::data::USER_BACKUP_TABLES {
        tables.insert((*table).into(), rows(a, b, table, "id"));
    }
    let mut settings = rows(a, b, "settings", "key");
    if let Some(settings) = settings.as_array_mut() {
        settings.retain(|row| {
            row["key"]
                .as_str()
                .is_some_and(|key| crate::data::USER_BACKUP_SETTINGS.contains(&key))
        });
        for setting in settings {
            sanitize_setting(setting);
        }
    }
    tables.insert("settings".into(), settings);
    let exported_at = [&a["exportedAt"], &b["exportedAt"]]
        .into_iter()
        .find(|value| value.is_string())
        .cloned()
        .unwrap_or(Value::Null);
    crate::data::backup_document(exported_at, Value::Object(tables))
}

pub fn sanitize_setting(row: &mut Value) {
    if row["key"] == "userPreferences" {
        if let Some(value) = row["value"].as_object_mut() {
            value.retain(|key, _| {
                matches!(
                    key.as_str(),
                    "departmentId" | "notifications" | "customization" | "theme"
                )
            });
            if let Some(notifications) = value
                .get_mut("notifications")
                .and_then(Value::as_object_mut)
            {
                notifications.retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "classes"
                            | "exams"
                            | "quizzes"
                            | "assignments"
                            | "classLeadMinutes"
                            | "examLeadMinutes"
                            | "assignmentLeadMinutes"
                    )
                });
            }
        }
        // Settings carry their content hash separately from their clocks.
        if let Ok(hash) = crate::data::versioned::content_hash(&row["value"]) {
            row["hash"] = Value::String(hash);
        }
    }
}

#[cfg(test)]
#[path = "../tests/data__cloud_merge.rs"]
mod tests;
