//! A person's record or setting as the fields that merge apart, and back.
use crate::workspace::fields::{Stamp, GROUPS, HISTORY, LISTS, SWITCHES};
use crate::workspace::records::text;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The record's own identity and stamps, which are no one's edit.
const STAMPS: &[&str] = &[
    "id",
    "key",
    "rev",
    "updatedAt",
    "updatedBy",
    "deletedAt",
    HISTORY,
    "hash",
];

/// Settings whose fields are merged apart.
const OBJECTS: &[&str] = &["academicProfile", "classGroups"];

pub type Units = BTreeMap<String, Value>;

/// The id a record of `table` has on every device. What there is one of, a
/// course's edits or one exam's correction, is named by what it is about; any
/// other record keeps the id it was made with.
pub fn identity(table: &str, row: &Value) -> Option<String> {
    let about = match table {
        "schedule_overrides" => text(row, "targetKey"),
        "intensive_schedules" => text(row, "courseId"),
        "course_overrides" => text(row, "courseId").or_else(|| text(row, "sourceKey")),
        "assignment_marks" => text(row, "sourceKey"),
        "calendar_exceptions" => text(row, "date"),
        _ => return text(row, "id").map(str::to_owned),
    };
    about.map(|about| format!("{table}:{about}"))
}

/// A record's content as the units that merge apart. `kind` is its table,
/// or the key of a setting. Nothing says a field is empty but its absence.
pub fn split(kind: &str, row: &Value) -> Units {
    let mut units = Units::new();
    let Some(object) = row.as_object() else {
        return units;
    };
    for (field, value) in object {
        if is_note(row, field) || is_empty(kind, field, value) {
            continue;
        }
        if let Some(unit) = crate::workspace::fields::group(kind, field) {
            let group = units.entry(unit.into()).or_insert_with(|| json!({}));
            group[field.as_str()] = value.clone();
        } else if let Some((_, _, key)) = LISTS
            .iter()
            .find(|(table, name, _)| *table == kind && name == field)
        {
            for item in value.as_array().into_iter().flatten() {
                let name = if key.is_empty() { item } else { &item[*key] };
                if let Some(name) = name.as_str() {
                    units.insert(format!("{field}/{name}"), item.clone());
                }
            }
        } else if field == "value" && OBJECTS.contains(&kind) && value.is_object() {
            for (name, value) in value.as_object().into_iter().flatten() {
                if !value.is_null() {
                    units.insert(format!("value/{name}"), value.clone());
                }
            }
        } else {
            units.insert(field.clone(), value.clone());
        }
    }
    units
}

/// Whether `field` of `row` is the store's note, not content. A setting is its
/// value: where its row came from is a note too.
fn is_note(row: &Value, field: &str) -> bool {
    STAMPS.contains(&field) || (field == "source" && row.get("key").is_some())
}

fn is_empty(kind: &str, field: &str, value: &Value) -> bool {
    value.is_null() || (*value == false && SWITCHES.contains(&(kind, field)))
}

/// The units a record writes out empty: null, or a switch that is off.
pub(super) fn written_empty(kind: &str, row: &Value) -> Vec<String> {
    let mut units = Vec::new();
    for (field, value) in row.as_object().into_iter().flatten() {
        if is_empty(kind, field, value) && !is_note(row, field) {
            let unit = crate::workspace::fields::group(kind, field).unwrap_or(field);
            units.push(unit.to_owned());
        }
    }
    if OBJECTS.contains(&kind) {
        for (name, value) in row["value"].as_object().into_iter().flatten() {
            if value.is_null() {
                units.push(format!("value/{name}"));
            }
        }
    }
    units
}

/// The record content `units` make up, a list's items in the order `at` says
/// they were written.
pub fn unite(kind: &str, units: &Units, at: impl Fn(&str) -> Stamp) -> Map<String, Value> {
    let mut row = Map::new();
    for (table, field) in SWITCHES {
        if *table == kind {
            row.insert((*field).into(), false.into());
        }
    }
    if OBJECTS.contains(&kind) {
        row.insert("value".into(), json!({}));
    }
    let mut lists: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
    for (table, field, _) in LISTS {
        if *table == kind {
            lists.insert(field, Vec::new());
        }
    }
    for (unit, value) in units {
        if GROUPS
            .iter()
            .any(|(table, name, _)| *table == kind && name == unit)
            && value.is_object()
        {
            row.extend(value.as_object().cloned().unwrap_or_default());
        } else if let Some((field, name)) = unit.split_once('/') {
            if let Some(items) = lists.get_mut(field) {
                items.push(unit);
            } else {
                row.entry(field).or_insert_with(|| json!({}))[name] = value.clone();
            }
        } else {
            row.insert(unit.clone(), value.clone());
        }
    }
    for (field, mut names) in lists {
        // Without names of their own, items are in their own order already.
        if LISTS
            .iter()
            .any(|(table, name, key)| *table == kind && *name == field && !key.is_empty())
        {
            names.sort_by(|a, b| at(a).cmp(&at(b)).then_with(|| a.cmp(b)));
        }
        // A record without the list keeps having none; a setting is its value.
        if !names.is_empty() || field == "value" {
            let items = names.into_iter().map(|name| units[name].clone()).collect();
            row.insert(field.into(), Value::Array(items));
        }
    }
    row
}
