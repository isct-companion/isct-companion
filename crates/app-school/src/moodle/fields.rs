//! One field of a record Moodle answered with, read as leniently as Moodle
//! sends it: a field that is missing or of another type reads as nothing.
use app_rules::school::lms::id_of;
use serde_json::Value;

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

/// An integer, which some fields send as a string; 0 when it is missing.
pub(super) fn integer(record: &Value, key: &str) -> i64 {
    stated_integer(record, key).unwrap_or(0)
}

/// [`integer`], where a missing one means something else than 0.
pub(super) fn stated_integer(record: &Value, key: &str) -> Option<i64> {
    match record.get(key)? {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// A yes or no, which some fields send as 1 or 0.
pub(super) fn flag(record: &Value, key: &str, default: bool) -> bool {
    match record.get(key) {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_i64().is_some_and(|n| n != 0),
        _ => default,
    }
}
