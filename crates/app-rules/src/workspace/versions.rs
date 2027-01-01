//! The version of a stored record: its content, the content's hash, and when
//! and by whom it was written.
use crate::error::RuleError;
use crate::workspace::records::{content_value, string_field};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionedValue {
    pub value: Value,
    pub hash: String,
    pub updated_at: String,
    pub updated_by: String,
    pub rev: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
}

fn canonical_number(number: &Number) -> Value {
    if let Some(value) = number.as_i64() {
        return Value::Number(value.into());
    }
    if let Some(value) = number.as_u64() {
        return Value::Number(value.into());
    }
    let value = number.as_f64().unwrap_or_default();
    if value.fract() == 0.0 && value >= i64::MIN as f64 && value <= i64::MAX as f64 {
        return Value::Number((value as i64).into());
    }
    Number::from_f64(value).map_or(Value::Null, Value::Number)
}

/// Writes every whole number without a fraction, as canonical JSON does.
pub fn canonical_numbers(value: &mut Value) {
    match value {
        Value::Object(object) => object.values_mut().for_each(canonical_numbers),
        Value::Array(values) => values.iter_mut().for_each(canonical_numbers),
        Value::Number(number) if number.is_f64() => *value = canonical_number(number),
        _ => {}
    }
}

fn canonicalize(value: &Value) -> Value {
    match value {
        Value::Object(object) => {
            let mut keys: Vec<_> = object.keys().collect();
            keys.sort_unstable();
            let mut sorted = Map::new();
            for key in keys {
                sorted.insert(key.clone(), canonicalize(&object[key]));
            }
            Value::Object(sorted)
        }
        Value::Array(values) => Value::Array(values.iter().map(canonicalize).collect()),
        Value::Number(number) => canonical_number(number),
        other => other.clone(),
    }
}

pub(crate) fn canonical_json(value: &Value) -> Result<String, RuleError> {
    serde_json::to_string(&canonicalize(value))
        .map_err(|_| RuleError::corrupt("value cannot be serialized as canonical JSON"))
}

pub fn content_hash(value: &Value) -> Result<String, RuleError> {
    let bytes = canonical_json(value)?;
    Ok(data_encoding::HEXLOWER.encode(&Sha256::digest(bytes.as_bytes())))
}

pub fn row_version(value: &Value) -> Result<VersionedValue, RuleError> {
    let content = content_value(value);
    Ok(VersionedValue {
        hash: content_hash(&content)?,
        value: content,
        updated_at: string_field(value, "updatedAt")?.to_string(),
        updated_by: string_field(value, "updatedBy")?.to_string(),
        rev: value
            .get("rev")
            .and_then(Value::as_u64)
            .ok_or_else(|| "record is missing rev".to_string())?,
        source: value
            .pointer("/source/provider")
            .and_then(Value::as_str)
            .map(str::to_string),
        deleted_at: value
            .get("deletedAt")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

pub fn setting_version(row: &Value) -> Result<VersionedValue, RuleError> {
    let value = row
        .get("value")
        .cloned()
        .ok_or_else(|| "setting row is missing value".to_string())?;
    Ok(VersionedValue {
        hash: content_hash(&value)?,
        value,
        updated_at: string_field(row, "updatedAt")?.to_string(),
        updated_by: string_field(row, "updatedBy")?.to_string(),
        rev: row
            .get("rev")
            .and_then(Value::as_u64)
            .ok_or_else(|| "setting row is missing rev".to_string())?,
        source: row
            .get("source")
            .and_then(Value::as_str)
            .map(str::to_string),
        deleted_at: row
            .get("deletedAt")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

#[cfg(test)]
#[path = "../tests/workspace__versions.rs"]
mod tests;
