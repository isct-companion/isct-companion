//! What a local write of a person's record or setting changes
//! (`approach/cloud-record-merge`). Forms save the whole record they show, so
//! the fields they changed are told by comparing it with the one stored.
//! Automerge's `update_object` compares too, but it deletes the keys that are
//! gone, and such a clear has no time and loses to any edit it had not seen.
use crate::merge::units::{split, Units};
use crate::workspace::{
    backup::USER_BACKUP_TABLES, checks::contract_shape, contracts::AcademicYearConfig,
    fields::HISTORY, initial::readable_profile,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const VIEW_FIELDS: &[&str] = &["editVersion", HISTORY];

/// Gives `next` what this version does not read of `previous`, which a later
/// one added: 1.4.2 wiped the rooms and extra class days that way. `kind` is
/// the table or the setting's key.
pub fn keep_unread(kind: &str, previous: &Value, next: &mut Units) {
    let known = match kind {
        "academicProfile" => {
            readable_profile(&previous["value"]).map(|value| json!({"value": value}))
        }
        _ if USER_BACKUP_TABLES.contains(&kind) => contract_shape(kind, previous).ok(),
        _ => return,
    };
    // Of a row this version cannot read at all, a write replaces everything.
    let Some(known) = known else { return };
    let known = split(kind, &known);
    for (unit, held) in split(kind, previous) {
        if kind == "academicProfile" && unit == "value/years" {
            if let Some(years) = next.get_mut(&unit) {
                keep_years(&held, years);
            }
            continue;
        }
        match (known.get(&unit), next.get_mut(&unit)) {
            (None, None) => {
                next.insert(unit, held);
            }
            (Some(known), Some(next)) => keep_within(&held, known, next),
            _ => {}
        }
    }
}

/// The form omits unreadable years. Match by academic year even when one
/// was repaired or the form reordered them. Omission of a readable year is
/// still an explicit removal.
fn keep_years(held: &Value, next: &mut Value) {
    let (Some(old), Some(years)) = (held.as_array(), next.as_array_mut()) else {
        return;
    };
    if old
        .iter()
        .filter_map(|year| AcademicYearConfig::deserialize(year).ok())
        .map(|year| json!(year))
        .eq(years.iter().cloned())
    {
        years.clone_from(old);
        return;
    }
    for year in old {
        let key = year["academicYear"].as_i64();
        let found = years
            .iter_mut()
            .find(|v| key.is_some() && v["academicYear"].as_i64() == key);
        match (found, AcademicYearConfig::deserialize(year)) {
            (Some(item), Ok(known)) => keep_within(year, &json!(known), item),
            (Some(item), Err(_)) => {
                // Use the repaired fields as the mask for this version's keys.
                keep_within(year, &item.clone(), item);
            }
            (None, Err(_)) => years.push(year.clone()),
            (None, Ok(_)) => {}
        }
    }
}

/// [`keep_unread`] inside a field that merges as one value.
fn keep_within(held: &Value, known: &Value, next: &mut Value) {
    if let (Value::Array(held), Value::Array(known), Value::Array(next)) = (held, known, &mut *next)
    {
        if known == next {
            next.clone_from(held);
            return;
        }
        // A later version may distinguish two items that compare equal
        // here. Each original can supply its unknown fields only once.
        let mut used = vec![false; known.len()];
        for item in next {
            if let Some(at) = known
                .iter()
                .enumerate()
                .position(|(i, v)| !used[i] && v == item)
            {
                used[at] = true;
                if let Some(original) = held.get(at) {
                    item.clone_from(original);
                }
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
