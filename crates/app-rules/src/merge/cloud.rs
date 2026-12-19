//! Pure, platform-independent merge of user-owned records: record by record,
//! and field by field within one (`edit_history`).
use crate::error::RuleError;
use crate::merge::edit_history;
use crate::workspace::backup::{backup_document, is_backup_setting, USER_BACKUP_TABLES};
use crate::workspace::records::content_value;
use crate::workspace::settings::legacy_preference_rows;
use crate::workspace::versions::content_hash;
use serde_json::Value;
use std::collections::BTreeMap;

pub fn document_rows<'a>(doc: &'a Value, table: &str) -> &'a [Value] {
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
pub fn backup_settings<'a>(rows: impl IntoIterator<Item = &'a Value>) -> Vec<Value> {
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

pub fn same_content(left: &Value, right: &Value) -> bool {
    content_value(left) == content_value(right) && left.get("deletedAt") == right.get("deletedAt")
}

/// The content fingerprint of a document. Only records count: the export time
/// of two otherwise equal snapshots must not make them different versions.
pub fn version(document: &Value) -> Result<String, RuleError> {
    let normalized = merge(document, document);
    Ok(format!("v1-{}", content_hash(&normalized["tables"])?))
}

/// Every copy, from any device and after any restore, merges record by
/// record. A restore writes newer revisions, so nothing needs to be replaced
/// wholesale (slotledger approach/cloud-recovery-retention).
pub fn merge(a: &Value, b: &Value) -> Value {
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
#[path = "../tests/merge__cloud.rs"]
mod tests;
