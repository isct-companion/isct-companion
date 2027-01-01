//! Carrying Core's values across the boundary: each type `build.rs` mirrors has
//! the same JSON as Core's own, so a value passes from one to the other as JSON.
use crate::{types::ErrorCode, SdkError};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

/// Core's deliberately dynamic payload fields, carried as validated JSON text.
/// The service and intent/query discriminants themselves remain typed.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JsonValue(pub serde_json::Value);

uniffi::custom_type!(JsonValue, String, {
    try_lift: |text| Ok(JsonValue(serde_json::from_str(&text)?)),
    lower: |value| value.0.to_string(),
});

/// A value of Core's as the shells have it. One that does not fit is a fault
/// of the SDK.
pub(crate) fn project<T: Serialize, U: DeserializeOwned>(value: T) -> Result<U, SdkError> {
    convert(value, ErrorCode::Internal)
}

/// A shell's value as Core has it. Foreign records can contain values Core
/// cannot represent, such as a list of the wrong length for a fixed array.
pub(crate) fn project_input<T: Serialize, U: DeserializeOwned>(value: T) -> Result<U, SdkError> {
    convert(value, ErrorCode::InvalidInput)
}

fn convert<T: Serialize, U: DeserializeOwned>(value: T, misfit: ErrorCode) -> Result<U, SdkError> {
    let value =
        serde_json::to_value(value).map_err(|error| SdkError::new(ErrorCode::Internal, error))?;
    serde_json::from_value(value).map_err(|error| SdkError::new(misfit, error))
}
