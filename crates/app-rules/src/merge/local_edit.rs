//! Every local write of a synced record or setting (`approach/cloud-record-merge`).
//! Writers build the new copy from the fields they know; 1.4.2 doing so wiped
//! the rooms and extra class days a later version had added, so the fields
//! this version does not read are written back here, for every writer.
use super::edit_history::{self, Restored};
use crate::error::RuleError;
use crate::workspace::{
    backup::{is_backup_setting, USER_BACKUP_TABLES},
    checks::{contract_shape, current_shape, read_as},
    fields::HISTORY,
    versions::content_hash,
};
use serde_json::Value;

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
    write(kind, previous, next, Restored::default(), rev, at, by)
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
    write(kind, previous, next, restored, rev, at, by)
}

fn write(
    kind: &str,
    previous: Option<&Value>,
    next: &mut Value,
    restored: Restored,
    rev: u64,
    at: &str,
    by: &str,
) -> Result<bool, RuleError> {
    *next = current_shape(kind, std::mem::take(next));
    if let Some(previous) = previous {
        if kind == "academicProfile" {
            let known =
                read_as::<crate::workspace::contracts::AcademicProfile>(kind, &previous["value"]);
            carry(
                &previous["value"],
                known,
                &mut next["value"],
                "value/",
                &restored,
            );
        } else if USER_BACKUP_TABLES.contains(&kind) {
            let previous = current_shape(kind, previous.clone());
            let known = contract_shape(kind, &previous);
            carry(&previous, known, next, "", &restored);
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
        && edit_history::record(kind, previous, next, &restored);
    Ok(cleared
        || match previous {
            None => true,
            Some(previous) if setting => previous["hash"] != next["hash"],
            Some(previous) => !super::cloud::same_content(previous, next),
        })
}

/// Nothing is carried from a `from` this version cannot read.
fn carry(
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
        if !value.is_null()
            && !VIEW_FIELDS.contains(&field.as_str())
            && known.get(field).is_none()
            && !to.contains_key(field)
            && !restored.names(&format!("{unit}{field}"))
        {
            to.insert(field.clone(), value.clone());
        }
    }
}
