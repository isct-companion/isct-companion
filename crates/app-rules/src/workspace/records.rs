//! Reading one record of the workspace document, and the fields every record
//! has.
use crate::error::RuleError;
use crate::workspace::fields::HISTORY;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

pub fn array<'a>(workspace: &'a Value, key: &str) -> &'a [Value] {
    workspace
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

/// Not tombstoned. Unlike [`visible`], a row the school no longer lists
/// still counts: course details keep cached rows until they are deleted.
pub fn not_deleted(row: &Value) -> bool {
    row.get("deletedAt").is_none_or(Value::is_null)
}

pub fn visible(value: &Value) -> bool {
    not_deleted(value) && value.get("missingSince").is_none_or(Value::is_null)
}

/// A membership of a course the person takes: one they did not withdraw from.
pub(crate) fn enrolled(membership: &Value) -> bool {
    visible(membership) && text(membership, "status") != Some("withdrawn")
}

pub fn visible_by_id<'a>(workspace: &'a Value, table: &str, id: &str) -> Option<&'a Value> {
    array(workspace, table)
        .iter()
        .find(|row| visible(row) && text(row, "id") == Some(id))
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

pub(crate) fn merge_object(target: &mut Value, source: Value) {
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
    /// `row` as Core reads it now, for a write Core decides itself.
    pub fn current(row: &Value) -> Result<Self, RuleError> {
        Ok(Self {
            id: string(row, "id")?.to_string(),
            version: string(row, "editVersion")?.to_owned(),
        })
    }
}

pub fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, RuleError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("record is missing {key}").into())
}
