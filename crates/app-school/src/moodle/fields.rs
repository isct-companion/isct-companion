//! One field of a record Moodle answered with, read as leniently as Moodle
//! sends it: a field that is missing or of another type reads as nothing.
use app_rules::school::lms::{decode_entities, id_of};
use serde_json::{Map, Value};

pub(super) fn text<'v>(record: &'v Value, key: &str) -> Option<&'v str> {
    record.get(key).and_then(Value::as_str)
}

/// The records of a list, none when it is missing.
pub(super) fn list<'v>(record: &'v Value, key: &str) -> &'v [Value] {
    record
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

pub(super) fn id(record: &Value, key: &str) -> Option<u64> {
    id_of(record.get(key))
}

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
