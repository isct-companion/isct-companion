//! Every local write of a synced record or setting (`approach/cloud-record-merge`).
//! Writers build the new copy from the fields they know; 1.4.2 doing so wiped
//! the rooms and extra class days a later version had added, so the fields
//! this version does not read are written back here, for every writer.
use super::edit_history::{self, Restored};
use crate::error::RuleError;
use crate::workspace::{
    backup::{is_backup_setting, USER_BACKUP_TABLES},
    checks::{contract_shape, current_shape, read_as},
    fields::{HISTORY, LISTS},
    versions::content_hash,
};
use serde_json::Value;
use std::collections::BTreeSet;

pub const VIEW_FIELDS: &[&str] = &["editVersion", "overlayId", HISTORY];

/// Returns whether the content changed. `kind` is the table or setting key.
pub fn edit(
    kind: &str,
    previous: Option<&Value>,
    next: &mut Value,
    rev: u64,
    at: &str,
    by: &str,
) -> Result<bool, RuleError> {
    write(
        kind,
        previous,
        next,
        Restored::default(),
        &BTreeSet::new(),
        (rev, at, by),
    )
}

/// [`edit`] that also writes the units `rewritten` where their value stays:
/// a choice that decides them along with the rest of the edit.
pub fn rewrite(
    kind: &str,
    previous: Option<&Value>,
    next: &mut Value,
    rewritten: &BTreeSet<String>,
    rev: u64,
    at: &str,
    by: &str,
) -> Result<bool, RuleError> {
    write(
        kind,
        previous,
        next,
        Restored::default(),
        rewritten,
        (rev, at, by),
    )
}

/// [`edit`] where `next` is a restored copy: what it cleared stays cleared.
pub fn restore(
    kind: &str,
    previous: Option<&Value>,
    next: &mut Value,
    rev: u64,
    at: &str,
    by: &str,
) -> Result<bool, RuleError> {
    let restored = Restored::of(kind, next);
    write(
        kind,
        previous,
        next,
        restored,
        &BTreeSet::new(),
        (rev, at, by),
    )
}

fn write(
    kind: &str,
    previous: Option<&Value>,
    next: &mut Value,
    restored: Restored,
    rewritten: &BTreeSet<String>,
    (rev, at, by): (u64, &str, &str),
) -> Result<bool, RuleError> {
    *next = current_shape(kind, std::mem::take(next));
    if let Some(previous) = previous {
        if kind == "academicProfile" {
            let known =
                read_as::<crate::workspace::contracts::AcademicProfile>(kind, &previous["value"]);
            carry(
                kind,
                &previous["value"],
                known,
                &mut next["value"],
                "value/",
                &restored,
            );
        } else if USER_BACKUP_TABLES.contains(&kind) {
            let previous = current_shape(kind, previous.clone());
            let known = contract_shape(kind, &previous);
            carry(kind, &previous, known, next, "", &restored);
        }
    }
    next["rev"] = rev.into();
    next["updatedAt"] = at.into();
    next["updatedBy"] = by.into();
    let setting = next.get("key").is_some();
    if setting {
        next["hash"] = content_hash(&next["value"])?.into();
    }
    let cleared = (USER_BACKUP_TABLES.contains(&kind) || is_backup_setting(kind))
        && edit_history::record(kind, previous, next, &restored, rewritten);
    Ok(cleared
        || match previous {
            None => true,
            Some(previous) if setting => previous["hash"] != next["hash"],
            Some(previous) => !super::cloud::same_content(previous, next),
        })
}

/// Nothing is carried from a `from` this version cannot read.
fn carry(
    kind: &str,
    from: &Value,
    known: Result<Value, RuleError>,
    to: &mut Value,
    unit: &str,
    restored: &Restored,
) {
    let (Some(from), Ok(known), Some(to)) = (from.as_object(), known, to.as_object_mut()) else {
        return;
    };
    for (field, value) in from {
        if value.is_null()
            || VIEW_FIELDS.contains(&field.as_str())
            || restored.names(&format!("{unit}{field}"))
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
