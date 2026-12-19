//! Every local write of a synced record or setting (`approach/cloud-record-merge`).
//! Writers build the new copy from the fields they know; 1.4.2 doing so wiped
//! the rooms and extra class days a later version had added, so the fields
//! this version does not read are written back here, for every writer.
use super::records::{contract_shape, current_shape, read_as};
use super::{cloud_merge, content_hash, edit_history, is_backup_setting, DataError};
use super::{Value, USER_BACKUP_TABLES};
use std::collections::BTreeSet;

pub(super) const VIEW_FIELDS: &[&str] = &["editVersion", "overlayId", edit_history::HISTORY];

/// Returns whether the content changed. `kind` is the table or setting key.
/// A restored `next` keeps its own history, so what that copy cleared stays
/// cleared.
pub(super) fn edit(
    kind: &str,
    previous: Option<&Value>,
    next: &mut Value,
    rev: u64,
    at: &str,
    by: &str,
) -> Result<bool, DataError> {
    if let Some(previous) = previous {
        let cleared = edit_history::own_units(next);
        if kind == "academicProfile" {
            let known = read_as::<crate::contracts::AcademicProfile>(kind, &previous["value"]);
            carry(
                &previous["value"],
                known,
                &mut next["value"],
                "value/",
                &cleared,
            );
        } else if USER_BACKUP_TABLES.contains(&kind) {
            let previous = current_shape(kind, previous.clone());
            let known = contract_shape(kind, &previous);
            carry(&previous, known, next, "", &cleared);
        }
    }
    next["rev"] = rev.into();
    next["updatedAt"] = at.into();
    next["updatedBy"] = by.into();
    let setting = next.get("key").is_some();
    if setting {
        next["hash"] = content_hash(&next["value"])?.into();
    }
    if USER_BACKUP_TABLES.contains(&kind) || is_backup_setting(kind) {
        edit_history::record(kind, previous, next);
    }
    Ok(match previous {
        None => true,
        Some(previous) if setting => previous["hash"] != next["hash"],
        Some(previous) => !cloud_merge::same_content(previous, next),
    })
}

/// A `from` this version cannot read at all is a later version's reshaping:
/// nothing is carried then.
fn carry(
    from: &Value,
    known: Result<Value, DataError>,
    to: &mut Value,
    unit: &str,
    cleared: &BTreeSet<String>,
) {
    let (Some(from), Ok(known), Some(to)) = (from.as_object(), known, to.as_object_mut()) else {
        return;
    };
    for (field, value) in from {
        let unit = format!("{unit}{field}");
        let named = cleared.iter().any(|name| {
            name.strip_prefix(&unit)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        });
        if !value.is_null()
            && !VIEW_FIELDS.contains(&field.as_str())
            && known.get(field).is_none()
            && !to.contains_key(field)
            && !named
        {
            to.insert(field.clone(), value.clone());
        }
    }
}
