//! A backup file edited outside the app, set against the file it was made
//! from. Only what the edit changed is taken, so what the person did in the
//! app meanwhile stays, and what both changed stops the whole edit.
use crate::error::RuleError;
use crate::merge::cloud::{backup_settings, document_rows};
use crate::merge::edit_history::{same_units, take_edit};
use crate::workspace::backup::{backup_document, USER_BACKUP_TABLES};
use crate::workspace::settings::synced_preference;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

type Rows = BTreeMap<String, Value>;

/// `current` with what `edited` changed of `original`: the whole document to
/// restore.
pub fn apply(original: &Value, edited: &Value, current: &Value) -> Result<Value, RuleError> {
    if original["exportedAt"] != edited["exportedAt"] {
        return Err(
            "the edited file is not a copy of the original: their exportedAt differ".into(),
        );
    }
    let mut conflicts = Vec::new();
    let mut tables = Map::new();
    for table in USER_BACKUP_TABLES {
        let [original, edited, current] = [original, edited, current]
            .map(|document| keyed(table, "id", document_rows(document, table).iter().cloned()));
        let rows = take(Some(table), &original?, &edited?, current?, |id, unit| {
            conflicts.push(place(table, id, unit));
        });
        tables.insert((*table).into(), rows.into_values().collect());
    }
    let [original, edited, now] = [original, edited, current].map(|document| {
        let rows = backup_settings(document_rows(document, "settings"));
        keyed("settings", "key", rows.into_iter())
    });
    let (original, edited) = (original?, edited?);
    // A restore puts a preference the file lacks back to its default; the
    // other settings have none to go back to.
    if let Some(key) = original
        .keys()
        .find(|key| !edited.contains_key(*key) && synced_preference(key).is_none())
    {
        return Err(format!("the setting {key} can be changed but not removed").into());
    }
    let rows = take(None, &original, &edited, now?, |key, unit| {
        conflicts.push(place("settings", key, unit));
    });
    tables.insert("settings".into(), rows.into_values().collect());
    if !conflicts.is_empty() {
        return Err(RuleError::Conflict(format!(
            "changed in the app too since the export, so nothing was applied: {}",
            conflicts.join(", ")
        )));
    }
    Ok(backup_document(
        current["exportedAt"].clone(),
        Value::Object(tables),
    ))
}

fn place(table: &str, id: &str, unit: Option<&str>) -> String {
    match unit {
        Some(unit) => format!("{table} {id} ({unit})"),
        None => format!("{table} {id}"),
    }
}

/// Copying a record without giving it an id of its own is refused: one of the
/// two would be lost.
fn keyed(table: &str, key: &str, rows: impl Iterator<Item = Value>) -> Result<Rows, RuleError> {
    let mut keyed = Rows::new();
    for row in rows {
        let name = row[key].as_str().unwrap_or_default().to_owned();
        if keyed.insert(name.clone(), row).is_some() {
            return Err(format!("{table} has two records {name}").into());
        }
    }
    Ok(keyed)
}

/// `current` with the edit's records. `table` is none for the settings, each
/// of which is a kind of its own. `conflict` hears of each record both
/// changed, and of which part when both kept it.
fn take(
    table: Option<&str>,
    original: &Rows,
    edited: &Rows,
    mut current: Rows,
    mut conflict: impl FnMut(&str, Option<&str>),
) -> Rows {
    for id in original
        .keys()
        .chain(edited.keys())
        .collect::<BTreeSet<_>>()
    {
        let kind = table.unwrap_or(id);
        let same = |a, b| same_units(kind, a, b);
        let [before, after, now] = [original, edited, &current]
            .map(|rows| rows.get(id).filter(|row| !row["deletedAt"].is_string()));
        match (before, after, now) {
            (None, None, _) | (Some(_), None, None) => {}
            (Some(before), None, Some(now)) if same(before, now) => {
                current.remove(id);
            }
            (None, Some(after), None) => {
                current.insert(id.clone(), after.clone());
            }
            (None, Some(after), Some(now)) if same(after, now) => {}
            (Some(before), Some(after), None) if same(before, after) => {}
            (Some(before), Some(after), Some(now)) => match take_edit(kind, before, after, now) {
                Ok(taken) => {
                    current.insert(id.clone(), taken);
                }
                Err(units) => units.iter().for_each(|unit| conflict(id, Some(unit))),
            },
            _ => conflict(id, None),
        }
    }
    current
}
