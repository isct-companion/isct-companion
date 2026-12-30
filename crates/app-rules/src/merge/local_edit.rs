//! What a local write of a person's record or setting changes
//! (`approach/cloud-record-merge`). Forms save the whole record they show, so
//! the fields they changed are told by comparing it with the one stored.
//! Automerge's `update_object` compares too, but it deletes the keys that are
//! gone, and such a clear has no time and loses to any edit it had not seen.
use crate::merge::units::{split, Units};
use crate::workspace::{
    backup::USER_BACKUP_TABLES,
    checks::{contract_shape, read_as},
    contracts::AcademicProfile,
    fields::HISTORY,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const VIEW_FIELDS: &[&str] = &["editVersion", HISTORY];

/// Gives `next` what this version does not read of `previous`, which a later
/// one added: 1.4.2 wiped the rooms and extra class days that way. `kind` is
/// the table or the setting's key.
pub fn keep_unread(kind: &str, previous: &Value, next: &mut Units) {
    let known = match kind {
        "academicProfile" => read_as::<AcademicProfile>(kind, &previous["value"])
            .map(|value| json!({"value": value})),
        _ if USER_BACKUP_TABLES.contains(&kind) => contract_shape(kind, previous),
        _ => return,
    };
    // Of a row this version cannot read at all, a write replaces everything.
    let Ok(known) = known else { return };
    let known = split(kind, &known);
    for (unit, held) in split(kind, previous) {
        match (known.get(&unit), next.get_mut(&unit)) {
            (None, None) => {
                next.insert(unit, held);
            }
            (Some(known), Some(next)) => keep_within(&held, known, next),
            _ => {}
        }
    }
}

/// [`keep_unread`] inside a field that merges as one value.
fn keep_within(held: &Value, known: &Value, next: &mut Value) {
    if let (Value::Array(held), Value::Array(known), Value::Array(next)) = (held, known, &mut *next)
    {
        // An item says nowhere which one it was. One that reads as before is
        // the same; a changed one is written as this version knows it.
        for item in next {
            let same = known.iter().position(|known| known == item);
            if let Some(held) = same.and_then(|at| held.get(at)) {
                item.clone_from(held);
            }
        }
        return;
    }
    let (Some(held), Some(known), Some(next)) =
        (held.as_object(), known.as_object(), next.as_object_mut())
    else {
        return;
    };
    for (field, value) in held.iter().filter(|(_, value)| !value.is_null()) {
        match (known.get(field), next.get_mut(field)) {
            (None, None) => {
                next.insert(field.clone(), value.clone());
            }
            (Some(known), Some(next)) => keep_within(value, known, next),
            _ => {}
        }
    }
}

/// The fields an edit of `previous` into `next` writes, null where it clears
/// one, and those `rewritten` whether or not they changed: a choice can
/// decide a field and leave it as it was.
pub fn changes(previous: &Units, mut next: Units, rewritten: &BTreeSet<String>) -> Units {
    let names: BTreeSet<String> = previous.keys().chain(next.keys()).cloned().collect();
    let mut changes = Units::new();
    for unit in names.iter().chain(rewritten.difference(&names)) {
        let value = next.remove(unit);
        if previous.get(unit) != value.as_ref() || rewritten.contains(unit) {
            changes.insert(unit.clone(), value.unwrap_or(Value::Null));
        }
    }
    changes
}

#[cfg(test)]
#[path = "../tests/merge__local_edit.rs"]
mod tests;
