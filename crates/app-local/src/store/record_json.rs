//! A record as the JSON that a school's payload, the person's document and
//! content hashes are made of.
use super::record::Record;
use super::DataError;
use app_rules::workspace::records::normalize_optional_nulls;
use app_rules::workspace::versions::canonical_numbers;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;

pub(super) fn from_row<R: Record + DeserializeOwned>(row: &Value) -> Result<R, DataError> {
    let mut record =
        R::deserialize(row).map_err(|error| format!("{} validation failed: {error}", R::TABLE))?;
    record.clear_skipped();
    Ok(record)
}

/// A field without a value is left out, or kept as the `null` its struct writes
/// when `NULLS`.
pub(super) fn to_row<R: Serialize, const NULLS: bool>(record: &R) -> Result<Value, DataError> {
    let mut row = serde_json::to_value(record)?;
    if !NULLS {
        normalize_optional_nulls(&mut row);
    }
    // Rows hold 2, not 2.0: two versions of one are compared.
    canonical_numbers(&mut row);
    Ok(row)
}

#[cfg(test)]
#[path = "../tests/data__tables.rs"]
mod tests;
