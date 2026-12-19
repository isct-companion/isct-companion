//! Which of two whole records is later.
use crate::workspace::course_ids::is_formal;
use serde_json::Value;
use std::cmp::Ordering;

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
pub fn compare(a: &Value, b: &Value) -> Ordering {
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
