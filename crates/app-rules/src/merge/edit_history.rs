//! Field-level merging of user-owned records (`approach/cloud-record-merge`).
//!
//! A record keeps beside its content when each of its fields was last written
//! (`history`), cleared fields and removed list items included. Merging takes
//! the later write of every field, so changes of different fields all stay, and
//! the copies of any number of devices come to the same record in any order and
//! over any clouds: taking a maximum is commutative, associative and idempotent.
//!
//! The time is a hybrid logical clock: this device's, but always past the
//! latest one the record already carries. An edit made knowing another is
//! therefore later than it, whatever the two clocks say; only edits made
//! unseen of each other are compared by the clocks.
//!
//! A record an earlier version wrote has no history, or one its later edit
//! left behind (`History::rev`). What it writes out then counts as written at
//! its edit time, a field written out empty included. What it leaves out says
//! nothing: absence is not deletion, so it never clears the other copy's
//! field, list item or setting key. Only a stamp clears.
use crate::merge::order::compare;
use crate::workspace::course_ids::is_formal;
use crate::workspace::fields::{GROUPS, HISTORY, LISTS, SWITCHES};
use crate::workspace::versions::content_hash;
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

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

/// When a write happened: the clock in milliseconds, the record revision of a
/// write by a version without this clock (0 otherwise), and the device.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
struct Stamp(i64, u64, String);

/// The app's own value, older than any write.
static UNWRITTEN: Stamp = Stamp(0, 0, String::new());

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Deletion {
    at: Stamp,
    /// The record's `deletedAt`, or none once it was brought back.
    deleted: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct History {
    /// The record revision this belongs to. Earlier versions raise `rev` and
    /// leave the history as it was.
    rev: u64,
    /// Cleared units included.
    fields: BTreeMap<String, Stamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deletion: Option<Deletion>,
}

impl History {
    fn at(&self, unit: &str) -> &Stamp {
        self.fields.get(unit).unwrap_or(&UNWRITTEN)
    }

    fn latest(&self) -> &Stamp {
        self.fields
            .values()
            .chain(self.deletion.iter().map(|deletion| &deletion.at))
            .fold(&UNWRITTEN, |latest, stamp| latest.max(stamp))
    }

    /// A deletion holds until a field is written after it: the edit of a
    /// device that did not know of it keeps the record when it is the later.
    /// What a conversion wrote is no one's edit and brings nothing back
    /// (`fields::by_conversion`).
    fn deleted_at(&self) -> Option<&str> {
        let deletion = self.deletion.as_ref()?;
        let written = self
            .fields
            .values()
            .filter(|at| !crate::workspace::fields::by_conversion(&at.2))
            .max()
            .unwrap_or(&UNWRITTEN);
        deletion
            .deleted
            .as_deref()
            .filter(|_| *written <= deletion.at)
    }
}

/// Settings whose fields are merged apart.
const OBJECTS: &[&str] = &["academicProfile", "classGroups"];
/// Settings every device starts with. Their first revision is the app's, not
/// the person's, so it is older than any edit.
const SEEDED: &[&str] = &["terms", "academicProfile", "classGroups"];

type Units = BTreeMap<String, Value>;

/// A record's content as the units that merge apart. `kind` is its table,
/// or the key of a setting.
fn split(kind: &str, row: &Value) -> Units {
    let mut units = Units::new();
    let Some(object) = row.as_object() else {
        return units;
    };
    for (field, value) in object {
        if STAMPS.contains(&field.as_str()) || value.is_null() {
            continue;
        }
        if *value == false && SWITCHES.contains(&(kind, field.as_str())) {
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

/// The record content `units` make up.
fn unite(kind: &str, units: &Units, history: &History) -> Map<String, Value> {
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
            names.sort_by(|a, b| history.at(a).cmp(history.at(b)).then_with(|| a.cmp(b)));
        }
        // A record without the list keeps having none; a setting is its value.
        if !names.is_empty() || field == "value" {
            let items = names.into_iter().map(|name| units[name].clone()).collect();
            row.insert(field.into(), Value::Array(items));
        }
    }
    row
}

fn revision(row: &Value) -> u64 {
    row["rev"].as_u64().unwrap_or(0)
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or_default()
}

fn milliseconds(at: &str) -> i64 {
    DateTime::parse_from_rfc3339(at).map_or(0, |at| at.timestamp_millis())
}

/// The history `row` carries, when it is of the row's own revision.
fn history_of(kind: &str, row: &Value) -> History {
    let own = row
        .get(HISTORY)
        .and_then(|history| History::deserialize(history).ok())
        .filter(|history| history.rev == revision(row));
    if let Some(history) = own {
        return history;
    }
    let deleted = row.get("deletedAt").and_then(Value::as_str);
    let at = if SEEDED.contains(&kind) && revision(row) <= 1 {
        UNWRITTEN.clone()
    } else {
        let at = [Some(text(row, "updatedAt")), deleted];
        Stamp(
            at.into_iter()
                .flatten()
                .map(milliseconds)
                .max()
                .unwrap_or(0),
            revision(row),
            text(row, "updatedBy").to_owned(),
        )
    };
    let mut fields = BTreeMap::new();
    if at != UNWRITTEN {
        fields.extend(split(kind, row).into_keys().map(|unit| (unit, at.clone())));
        for (field, value) in row.as_object().into_iter().flatten() {
            let empty =
                value.is_null() || (*value == false && SWITCHES.contains(&(kind, field.as_str())));
            if empty && !STAMPS.contains(&field.as_str()) {
                let unit = crate::workspace::fields::group(kind, field).unwrap_or(field);
                fields.insert(unit.to_owned(), at.clone());
            }
        }
        if OBJECTS.contains(&kind) {
            for (name, value) in row["value"].as_object().into_iter().flatten() {
                if value.is_null() {
                    fields.insert(format!("value/{name}"), at.clone());
                }
            }
        }
    }
    History {
        rev: revision(row),
        deletion: deleted.map(|deleted| Deletion {
            at: at.clone(),
            deleted: Some(deleted.to_owned()),
        }),
        fields,
    }
}

/// Between two values of one write that differ: one over none, the one naming
/// courses by formal id (`course_keys`), else a fixed one.
fn preferred(a: Option<&Value>, b: Option<&Value>) -> Ordering {
    let formal = |value: Option<&Value>| {
        value
            .and_then(|value| value.as_str().or_else(|| value["courseId"].as_str()))
            // A weekly session's key starts with its course.
            .and_then(|reference| reference.split("-weekly-").next())
            .is_some_and(is_formal)
    };
    let canonical = |value: Option<&Value>| {
        value.map(|value| {
            let mut value = value.clone();
            value.sort_all_objects();
            value.to_string()
        })
    };
    if a == b {
        return Ordering::Equal;
    }
    formal(a)
        .cmp(&formal(b))
        .then_with(|| canonical(a).cmp(&canonical(b)))
}

/// Which of two writes of one unit of a record of `kind` holds: the later.
/// In a session record (slotledger `7crxyp`), what the person wrote, a lesson
/// they chose included, holds over what the conversion of the old format
/// worked out (`fields::by_conversion`), whatever their times; two of the
/// person's, or two of the conversion's, go by time.
fn outranks(kind: &str, a: &Stamp, b: &Stamp) -> Ordering {
    let written = |at: &Stamp| {
        kind == "session_records"
            && *at != UNWRITTEN
            && !crate::workspace::fields::by_conversion(&at.2)
    };
    written(a).cmp(&written(b)).then_with(|| a.cmp(b))
}

/// Merges two copies of one record: the later write of every field.
pub fn merge(kind: &str, a: &Value, b: &Value) -> Value {
    if a == b {
        return a.clone();
    }
    let (mine, theirs) = (history_of(kind, a), history_of(kind, b));
    let (my_units, their_units) = (split(kind, a), split(kind, b));
    let mut units = Units::new();
    let mut history = History::default();
    let named: BTreeSet<&String> = my_units
        .keys()
        .chain(their_units.keys())
        .chain(mine.fields.keys())
        .chain(theirs.fields.keys())
        .collect();
    for unit in named {
        let here = (mine.at(unit), my_units.get(unit));
        let there = (theirs.at(unit), their_units.get(unit));
        let later = outranks(kind, here.0, there.0).then_with(|| preferred(here.1, there.1));
        let (at, value) = if later.is_ge() { here } else { there };
        if let Some(value) = value {
            units.insert(unit.clone(), value.clone());
        }
        if *at != UNWRITTEN {
            history.fields.insert(unit.clone(), at.clone());
        }
    }
    history.deletion = [&mine.deletion, &theirs.deletion]
        .into_iter()
        .flatten()
        .max_by(|a, b| a.at.cmp(&b.at).then_with(|| a.deleted.cmp(&b.deleted)))
        .cloned();

    // The copy that is the result already stays as it is, unless the other has
    // the higher revision: an earlier version keeps one copy whole, by its
    // revision, and must take the result over both.
    let (newest, own, content) = if compare(a, b).is_ge() {
        (a, mine, my_units)
    } else {
        (b, theirs, their_units)
    };
    if content == units && (History { rev: 0, ..own }) == history {
        return newest.clone();
    }
    let mut row = unite(kind, &units, &history);
    for key in ["id", "key"] {
        if let Some(name) = newest.get(key) {
            row.insert(key.into(), name.clone());
        }
    }
    // A setting always has a value, null when it was cleared.
    if row.contains_key("key") {
        let value = row.entry("value").or_insert(Value::Null).clone();
        if let Ok(hash) = content_hash(&value) {
            row.insert("hash".into(), hash.into());
        }
    }
    history.rev = revision(a).max(revision(b)) + 1;
    row.insert("rev".into(), history.rev.into());
    let edited = [a, b]
        .into_iter()
        .max_by_key(|row| {
            let at = text(row, "updatedAt");
            (milliseconds(at), at, text(row, "updatedBy"))
        })
        .unwrap_or(a);
    row.insert("updatedAt".into(), edited["updatedAt"].clone());
    row.insert("updatedBy".into(), edited["updatedBy"].clone());
    if let Some(deleted) = history.deleted_at() {
        row.insert("deletedAt".into(), deleted.into());
    }
    row.insert(HISTORY.into(), json!(history));
    Value::Object(row)
}

/// When a write happened, as a merge orders it: milliseconds, the record
/// revision of a write by a version without the clock, and the device.
pub type WriteTime = (i64, u64, String);

/// What a stored row says of its writes, as a merge reads it: when each
/// unit was last written, a cleared one (named here, absent from the row)
/// included, and when the row was deleted, if it stands deleted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub fields: BTreeMap<String, WriteTime>,
    pub deleted: Option<WriteTime>,
}

/// [`Written`] of a stored `row`: its own history, or the edit time of a row
/// an earlier version wrote.
pub fn written(kind: &str, row: &Value) -> Written {
    let history = history_of(kind, row);
    let time = |at: &Stamp| (at.0, at.1, at.2.clone());
    Written {
        deleted: history
            .deleted_at()
            .and(history.deletion.as_ref())
            .map(|deletion| time(&deletion.at)),
        fields: history
            .fields
            .iter()
            .map(|(unit, at)| (unit.clone(), time(at)))
            .collect(),
    }
}

/// What a restored copy says of its fields, read before the restore
/// restamps it and the way a merge reads it: a copy 1.4.2 wrote has no
/// history, and its `pinned: false` would otherwise lose to an older pin.
#[derive(Default)]
pub(super) struct Restored(History);

impl Restored {
    pub(super) fn of(kind: &str, row: &Value) -> Self {
        Self(history_of(kind, row))
    }

    /// Whether the copy's history names `field`, or an item of it.
    pub(super) fn names(&self, field: &str) -> bool {
        self.0.fields.keys().any(|unit| {
            unit.strip_prefix(field)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }
}

/// Records a local edit of `previous` into `next`, which already carries its
/// new revision, time and device. A restored copy's clears are written again
/// where this device does not know them: an item it never saw would
/// otherwise come back from an older copy. The units `rewritten` count as
/// written whether or not they changed. Returns whether any unit was written
/// without a change of content.
pub(super) fn record(
    kind: &str,
    previous: Option<&Value>,
    next: &mut Value,
    restored: &Restored,
    rewritten: &BTreeSet<String>,
) -> bool {
    let seen = restored.0.latest().0;
    let mut history = previous.map_or_else(History::default, |row| history_of(kind, row));
    let old = previous.map(|row| split(kind, row)).unwrap_or_default();
    let units = split(kind, next);
    let at = Stamp(
        milliseconds(text(next, "updatedAt")).max(history.latest().0.max(seen) + 1),
        0,
        text(next, "updatedBy").to_owned(),
    );
    for unit in old.keys().chain(units.keys()).collect::<BTreeSet<_>>() {
        if old.get(unit) != units.get(unit) {
            history.fields.insert(unit.clone(), at.clone());
        }
    }
    let mut cleared = false;
    for unit in rewritten {
        if old.get(unit) == units.get(unit) {
            history.fields.insert(unit.clone(), at.clone());
            cleared = true;
        }
    }
    for (unit, when) in &restored.0.fields {
        if !units.contains_key(unit) && history.at(unit) < when {
            history.fields.insert(unit.clone(), at.clone());
            cleared = true;
        }
    }
    let deleted = next.get("deletedAt").and_then(Value::as_str);
    if deleted.is_some() || history.deleted_at().is_some() {
        history.deletion = Some(Deletion {
            at,
            deleted: deleted.map(str::to_owned),
        });
    }
    history.rev = revision(next);
    next[HISTORY] = json!(history);
    cleared
}

#[cfg(test)]
#[path = "../tests/merge__edit_history.rs"]
mod tests;
