//! Pure, platform-independent merge of user-owned records: record by record,
//! and field by field within one (`edit_history`).
use super::{edit_history, DataError};
use app_rules::workspace::backup::{backup_document, is_backup_setting, USER_BACKUP_TABLES};
use app_rules::workspace::course_ids::is_formal;
use app_rules::workspace::records::content_value;
use app_rules::workspace::settings::legacy_preference_rows;
use app_rules::workspace::versions::content_hash;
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

fn canonical_payload(row: &Value) -> String {
    let mut sorted = row.clone();
    sorted.sort_all_objects();
    sorted.to_string()
}

/// Which of two whole records is later, for those whose edits nothing tells
/// apart (`edit_history::merge`) and for aliases of one target.
pub(crate) fn compare(a: &Value, b: &Value) -> Ordering {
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
        .then_with(|| {
            if a == b {
                Ordering::Equal
            } else {
                canonical_payload(a).cmp(&canonical_payload(b))
            }
        })
}

/// Whether a record names its course by a formal id (`course_keys`).
fn formal_reference(row: &Value) -> bool {
    row.get("courseId")
        .and_then(Value::as_str)
        .is_some_and(is_formal)
}

pub(super) fn document_rows<'a>(doc: &'a Value, table: &str) -> &'a [Value] {
    doc["tables"][table]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn rows(a: &Value, b: &Value, table: &str) -> Value {
    let mut records = BTreeMap::new();
    for row in document_rows(a, table)
        .iter()
        .chain(document_rows(b, table))
    {
        join(&mut records, table, row, "id");
    }
    Value::Array(records.into_values().collect())
}

fn join(records: &mut BTreeMap<String, Value>, kind: &str, row: &Value, key: &str) {
    let Some(id) = row[key].as_str() else { return };
    let joined = match records.get(id) {
        Some(held) => edit_history::merge(kind, held, row),
        None => row.clone(),
    };
    records.insert(id.into(), joined);
}

/// Normalize old preference bundles before comparing the same individual
/// preferences from multiple copies or applying a local restore.
pub(super) fn backup_settings<'a>(rows: impl IntoIterator<Item = &'a Value>) -> Vec<Value> {
    let mut records = BTreeMap::new();
    for row in rows {
        if let Some(key) = row["key"].as_str().filter(|key| is_backup_setting(key)) {
            join(&mut records, key, row, "key");
        }
        for setting in legacy_preference_rows(row) {
            let key = setting["key"].as_str().unwrap_or_default();
            join(&mut records, key, &setting, "key");
        }
    }
    records.into_values().collect()
}

pub(super) fn same_content(left: &Value, right: &Value) -> bool {
    content_value(left) == content_value(right) && left.get("deletedAt") == right.get("deletedAt")
}

/// The content fingerprint of a document. Only records count: the export time
/// of two otherwise equal snapshots must not make them different versions.
pub(crate) fn version(document: &Value) -> Result<String, DataError> {
    let normalized = merge(document, document);
    Ok(format!("v1-{}", content_hash(&normalized["tables"])?))
}

/// Every copy, from any device and after any restore, merges record by
/// record. A restore writes newer revisions, so nothing needs to be replaced
/// wholesale (slotledger approach/cloud-recovery-retention).
pub(crate) fn merge(a: &Value, b: &Value) -> Value {
    let mut tables = serde_json::Map::new();
    // This whitelist is also used by backup/import: device state and school
    // caches cannot enter sync even through an older or foreign cloud copy.
    for table in USER_BACKUP_TABLES {
        tables.insert((*table).into(), rows(a, b, table));
    }
    let settings = document_rows(a, "settings")
        .iter()
        .chain(document_rows(b, "settings"));
    tables.insert("settings".into(), Value::Array(backup_settings(settings)));
    let exported_at = [&a["exportedAt"], &b["exportedAt"]]
        .into_iter()
        .find(|value| value.is_string())
        .cloned()
        .unwrap_or(Value::Null);
    backup_document(exported_at, Value::Object(tables))
}

#[cfg(test)]
#[path = "../tests/data__cloud_merge.rs"]
mod tests;
