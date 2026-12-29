//! What a local write of a person's record or setting changes
//! (`approach/cloud-record-merge`). Writers build the new copy from the
//! fields they know; 1.4.2 doing so wiped the rooms and extra class days a
//! later version had added, so the fields this version does not read are
//! kept here, for every writer.
use crate::error::RuleError;
use crate::merge::units::{split, Units};
use crate::workspace::{
    backup::USER_BACKUP_TABLES,
    checks::{contract_shape, current_shape, read_as},
    fields::{HISTORY, LISTS},
};
use serde_json::Value;
use std::collections::BTreeSet;

pub const VIEW_FIELDS: &[&str] = &["editVersion", HISTORY];

/// `next` as it is stored over `previous`: with the fields of `previous` this
/// version does not read, but for those `named` says a restored copy itself
/// speaks of. `kind` is the table or the setting's key.
pub fn over(kind: &str, previous: Option<&Value>, next: Value, named: &BTreeSet<String>) -> Value {
    let mut next = current_shape(kind, next);
    let Some(previous) = previous else {
        return next;
    };
    if kind == "academicProfile" {
        let known =
            read_as::<crate::workspace::contracts::AcademicProfile>(kind, &previous["value"]);
        carry(kind, &previous["value"], known, &mut next["value"], "value/", named);
    } else if USER_BACKUP_TABLES.contains(&kind) {
        let previous = current_shape(kind, previous.clone());
        let known = contract_shape(kind, &previous);
        carry(kind, &previous, known, &mut next, "", named);
    }
    next
}

/// The fields an edit of `previous` into `next` writes, null where it clears
/// one, and those `rewritten` whether or not they changed: a choice can
/// decide a field and leave it as it was.
pub fn changes(
    kind: &str,
    previous: Option<&Value>,
    next: &Value,
    rewritten: &BTreeSet<String>,
) -> Units {
    let old = previous.map(|row| split(kind, row)).unwrap_or_default();
    let mut new = split(kind, next);
    let names: BTreeSet<String> = old.keys().chain(new.keys()).cloned().collect();
    let mut changes = Units::new();
    for unit in names.iter().chain(rewritten.difference(&names)) {
        let value = new.remove(unit);
        if old.get(unit) != value.as_ref() || rewritten.contains(unit) {
            changes.insert(unit.clone(), value.unwrap_or(Value::Null));
        }
    }
    changes
}

/// Nothing is carried from a `from` this version cannot read.
fn carry(
    kind: &str,
    from: &Value,
    known: Result<Value, RuleError>,
    to: &mut Value,
    unit: &str,
    named: &BTreeSet<String>,
) {
    let (Some(from), Ok(known), Some(to)) = (from.as_object(), known, to.as_object_mut()) else {
        return;
    };
    for (field, value) in from {
        if value.is_null()
            || VIEW_FIELDS.contains(&field.as_str())
            || names(named, &format!("{unit}{field}"))
        {
            continue;
        }
        match (known.get(field), to.get_mut(field)) {
            (None, None) => {
                to.insert(field.clone(), value.clone());
            }
            (Some(known), Some(to)) => {
                let list = LISTS
                    .iter()
                    .find(|(table, name, key)| *table == kind && name == field && !key.is_empty());
                carry_within(value, known, to, list.map(|(_, _, key)| *key));
            }
            _ => {}
        }
    }
}

/// [`carry`] inside a field both copies have. Items of a list are the same
/// only where `key` names them; any other list is written whole.
fn carry_within(from: &Value, known: &Value, to: &mut Value, key: Option<&str>) {
    match (from, known, to) {
        (Value::Object(from), Value::Object(known), Value::Object(to)) => {
            for (field, value) in from.iter().filter(|(_, value)| !value.is_null()) {
                match (known.get(field), to.get_mut(field)) {
                    (None, None) => {
                        to.insert(field.clone(), value.clone());
                    }
                    (Some(known), Some(to)) => carry_within(value, known, to, None),
                    _ => {}
                }
            }
        }
        (Value::Array(from), Value::Array(known), Value::Array(to)) => {
            let Some(key) = key else { return };
            for (from, known) in from.iter().zip(known) {
                if let Some(to) = to.iter_mut().find(|to| to[key] == from[key]) {
                    carry_within(from, known, to, None);
                }
            }
        }
        _ => {}
    }
}

/// Whether `units` have `field`, or an item of it.
fn names(units: &BTreeSet<String>, field: &str) -> bool {
    units.iter().any(|unit| {
        unit.strip_prefix(field)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

#[cfg(test)]
#[path = "../tests/merge__local_edit.rs"]
mod tests;
