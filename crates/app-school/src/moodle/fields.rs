//! Reading and picking fields of the LMS's records.
use app_rules::school::lms::decode_entities;
use serde_json::{Map, Value};

/// A copy of `value` with only `keys`, as the extractor kept its records.
pub(crate) fn pick(value: &Value, keys: &[&str]) -> Value {
    let mut out = Map::new();
    for key in keys {
        if let Some(field) = value.get(*key) {
            out.insert((*key).to_string(), field.clone());
        }
    }
    Value::Object(out)
}

pub(super) fn flag(value: Option<&Value>, default: bool) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_i64().is_some_and(|n| n != 0),
        _ => default,
    }
}

pub(super) fn decode_fields(value: &mut Value, keys: &[&str]) {
    for key in keys {
        if let Some(Value::String(text)) = value.get_mut(*key) {
            *text = decode_entities(text);
        }
    }
}
