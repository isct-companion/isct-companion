//! Reading one record of the workspace document, and the fields every record
//! has.
use crate::error::RuleError;
use crate::workspace::contracts::SyncMeta;
use crate::workspace::fields::HISTORY;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

pub fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// A string field, or "" when it is missing or not a string.
pub fn text_or_empty<'a>(value: &'a Value, key: &str) -> &'a str {
    text(value, key).unwrap_or_default()
}

/// Not tombstoned.
pub fn not_deleted(row: &Value) -> bool {
    row.get("deletedAt").is_none_or(Value::is_null)
}

pub fn content_value(value: &Value) -> Value {
    let mut value = value.clone();
    if let Some(object) = value.as_object_mut() {
        for key in ["rev", "updatedAt", "updatedBy", "deletedAt", HISTORY] {
            object.remove(key);
        }
    }
    value
}

pub fn string_field<'a>(value: &'a Value, key: &str) -> Result<&'a str, RuleError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| RuleError::from(format!("record is missing {key}")))
}

pub(crate) fn updated_at(row: &Value) -> Result<DateTime<FixedOffset>, RuleError> {
    DateTime::parse_from_rfc3339(string_field(row, "updatedAt")?)
        .map_err(|_| RuleError::from("overlay updatedAt must be RFC 3339"))
}

/// Optional contract fields are omitted on the wire. The two model fields
/// whose absence has domain meaning remain explicitly nullable.
pub fn normalize_optional_nulls(value: &mut Value) {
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

// (`approach/single-commit-path-events`)
/// The row being edited, at the version it was read. The save is refused when
/// the row changed or was deleted since.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditedRow {
    pub id: String,
    pub version: String,
}

impl EditedRow {
    /// A row as Core reads it now, for a write Core decides itself.
    pub fn current(row: &SyncMeta) -> Result<Self, RuleError> {
        let version = row.edit_version.clone();
        Ok(Self {
            id: row.id.clone(),
            version: version.ok_or("record is missing editVersion")?,
        })
    }
}

pub fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, RuleError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("record is missing {key}").into())
}
