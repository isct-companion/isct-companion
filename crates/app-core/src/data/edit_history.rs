//! Field-level merging of user-owned records (`approach/cloud-record-merge`).
//!
//! A record keeps, beside its content, which edit last wrote each of its
//! fields and how many edits of each device it has seen (`history`). Two
//! copies then say by themselves what is new in either: an edit one copy has
//! seen and no longer holds was replaced there, and an edit it has not seen is
//! new to it. Fields changed on one side only merge; a field both sides
//! changed unseen of each other is a conflict, which shows the newer value and
//! keeps the other beside it until someone chooses or edits the field.
//!
//! The merge needs no common ancestor and gives the same record in any order,
//! so it holds for any combination of cloud providers. It is the
//! multi-value register of optimized CRDT maps (dots plus a version vector);
//! the available CRDT crates own the whole document and its storage, which
//! these records, read and written by earlier versions too, cannot give them.
//!
//! A record an earlier version wrote has no history, or one its later edit
//! left behind (`History::rev`). Its fields then count as written by that
//! edit, of unknown order (`Edit::unsure`): the newer value wins unasked.
use super::{cloud_merge, DataError};
use crate::merge::merge_text;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

/// The record field the history is kept in. Views never carry it.
pub(super) const HISTORY: &str = "history";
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

/// One edit: the `n`th a device made to the record, and when.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Edit {
    by: String,
    n: u64,
    at: String,
    /// Made by a version that kept no history.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    unsure: bool,
}

impl Edit {
    fn time(&self) -> Option<DateTime<Utc>> {
        DateTime::parse_from_rfc3339(&self.at)
            .ok()
            .map(|at| at.to_utc())
    }

    /// Which of two concurrent edits is newer, the same on every device.
    fn newer(&self, other: &Self) -> Ordering {
        self.time()
            .cmp(&other.time())
            .then_with(|| self.n.cmp(&other.n))
            .then_with(|| self.by.cmp(&other.by))
    }

    fn same(&self, other: &Self) -> bool {
        self.by == other.by && self.n == other.n
    }
}

/// The edits of each device a copy has seen, as the number of the last.
type Seen = BTreeMap<String, u64>;

fn has_seen(seen: &Seen, edit: &Edit) -> bool {
    seen.get(&edit.by).is_some_and(|n| *n >= edit.n)
}

fn join_seen(into: &mut Seen, other: &Seen) {
    for (device, n) in other {
        let last = into.entry(device.clone()).or_default();
        *last = (*last).max(*n);
    }
}

/// A value a field has or had, with the edit that wrote it; `None` is a
/// field that was cleared.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Version {
    #[serde(flatten)]
    edit: Edit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Deletion {
    #[serde(flatten)]
    edit: Edit,
    /// What the deletion knew of: an edit it did not is in conflict with it.
    seen: Seen,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct History {
    /// The record revision this belongs to. Earlier versions raise `rev` and
    /// leave the history as it was.
    rev: u64,
    seen: Seen,
    fields: BTreeMap<String, Edit>,
    /// The losing values of fields in conflict.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    rivals: BTreeMap<String, Vec<Version>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deletion: Option<Deletion>,
}

/// Fields that only mean something together, merged as one.
const GROUPS: &[(&str, &str, &[&str])] = &[
    (
        "schedule_overrides",
        "when",
        &["date", "periods", "startTime", "endTime"],
    ),
    ("calendar_exceptions", "day", &["type", "replacementDay"]),
    ("personal_events", "when", &["days", "startTime", "endTime"]),
    (
        "intensive_schedules",
        "when",
        &["from", "to", "periods", "days"],
    ),
    ("manual_courses", "credits", &["credits", "creditSplit"]),
];
/// Lists merged item by item: the field, and what names an item (the item
/// itself when empty).
const LISTS: &[(&str, &str, &str)] = &[
    ("course_overrides", "lessonLog", "occurrence"),
    ("course_overrides", "extraClasses", ""),
    ("terms", "value", ""),
];
/// Settings whose fields are merged apart.
const OBJECTS: &[&str] = &["academicProfile", "classGroups"];
/// Switches that are off until someone turns them on: a new record writing
/// `false` is no edit of them.
const SWITCHES: &[(&str, &str)] = &[
    ("assignment_marks", "hidden"),
    ("assignment_marks", "pinned"),
    ("schedule_overrides", "hidden"),
];
/// Settings every device starts with. Their first revision is the app's, not
/// the person's, so it never stands against an edit.
const SEEDED: &[&str] = &["terms", "academicProfile", "classGroups"];

fn is_list(kind: &str, unit: &str) -> bool {
    unit.split_once('/').is_some_and(|(field, _)| {
        LISTS
            .iter()
            .any(|(table, name, _)| *table == kind && *name == field)
    })
}

type Units = BTreeMap<String, Value>;

/// A record's content as the units that merge apart. `kind` is its table,
/// or the key of a setting.
fn split(kind: &str, row: &Value) -> Units {
    let mut units = Units::new();
    let Some(object) = row.as_object() else {
        return units;
    };
    let grouped = |field: &str| {
        GROUPS
            .iter()
            .find(|(table, _, fields)| *table == kind && fields.contains(&field))
    };
    for (field, value) in object {
        if STAMPS.contains(&field.as_str()) || value.is_null() {
            continue;
        }
        if *value == false && SWITCHES.contains(&(kind, field.as_str())) {
            continue;
        }
        if let Some((_, unit, _)) = grouped(field) {
            let group = units.entry((*unit).into()).or_insert_with(|| json!({}));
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

/// The record content `units` make up; `order` sorts a list's items.
fn unite(kind: &str, units: &Units, order: impl Fn(&str, &str) -> Ordering) -> Map<String, Value> {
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
        names.sort_by(|a, b| order(a, b).then_with(|| a.cmp(b)));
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

fn stored_history(row: &Value) -> Option<History> {
    row.get(HISTORY)
        .and_then(|history| serde_json::from_value(history.clone()).ok())
}

/// A record read with a history that covers every field of it.
struct Copy {
    units: Units,
    history: History,
}

impl Copy {
    fn read(kind: &str, row: &Value) -> Self {
        let units = split(kind, row);
        let stored = stored_history(row);
        let deleted = row.get("deletedAt").and_then(Value::as_str);
        if let Some(history) = stored
            .as_ref()
            .filter(|history| history.rev == revision(row))
        {
            return Self {
                units,
                history: history.clone(),
            };
        }
        let edit = Edit {
            by: text(row, "updatedBy").to_owned(),
            n: revision(row),
            at: deleted.unwrap_or(text(row, "updatedAt")).to_owned(),
            unsure: true,
        };
        // What an earlier version edited, it read with the history it left.
        let left = stored.unwrap_or_default();
        let mut history = History {
            rev: revision(row),
            seen: left.seen,
            ..History::default()
        };
        if SEEDED.contains(&kind) && revision(row) <= 1 {
            return Self { units, history };
        }
        join_seen(&mut history.seen, &Seen::from([(edit.by.clone(), edit.n)]));
        history.fields = left
            .fields
            .into_keys()
            .filter(|unit| !is_list(kind, unit))
            .chain(units.keys().cloned())
            .map(|unit| (unit, edit.clone()))
            .collect();
        history.deletion = deleted.map(|_| Deletion {
            edit,
            seen: history.seen.clone(),
        });
        Self { units, history }
    }

    /// The values `unit` has here: its own and those it is in conflict with.
    fn versions(&self, unit: &str) -> Vec<Version> {
        let own = self.history.fields.get(unit).map(|edit| Version {
            edit: edit.clone(),
            value: self.units.get(unit).cloned(),
        });
        own.into_iter()
            .chain(self.history.rivals.get(unit).into_iter().flatten().cloned())
            .collect()
    }
}

/// Between two records of one edit that differ, the one naming courses by
/// formal id (`course_keys`), else a fixed one.
fn preferred(a: &Version, b: &Version) -> Ordering {
    let formal = |version: &Version| {
        version
            .value
            .as_ref()
            .and_then(|value| value.as_str().or_else(|| value["courseId"].as_str()))
            .is_some_and(super::course_keys::is_formal)
    };
    formal(a)
        .cmp(&formal(b))
        .then_with(|| canonical(&a.value).cmp(&canonical(&b.value)))
}

fn canonical(value: &Option<Value>) -> String {
    let mut value = json!(value);
    value.sort_all_objects();
    value.to_string()
}

/// The versions of one field that neither side replaced, newest first.
fn surviving(
    (mine, seen_here): (Vec<Version>, &Seen),
    (theirs, seen_there): (Vec<Version>, &Seen),
) -> Vec<Version> {
    let all: Vec<Version> = mine.iter().chain(&theirs).cloned().collect();
    let mut kept: Vec<Version> = Vec::new();
    for (versions, others, seen) in [(&mine, &theirs, seen_there), (&theirs, &mine, seen_here)] {
        for version in versions {
            let held = others.iter().any(|other| other.edit.same(&version.edit));
            if held || !has_seen(seen, &version.edit) {
                kept.push(version.clone());
            }
        }
    }
    // Each side dropped the other's as settled; the order settles it alike.
    if kept.is_empty() {
        kept = all;
    }
    kept.sort_by(|a, b| b.edit.newer(&a.edit).then_with(|| preferred(b, a)));
    kept.dedup_by(|later, first| later.edit.same(&first.edit));
    // The same value written twice is no conflict, and neither is one whose
    // order no one recorded.
    let asked = kept.first().is_some_and(|first| !first.edit.unsure);
    let mut distinct: Vec<Version> = Vec::new();
    for version in kept {
        let first = distinct.is_empty();
        if first
            || (asked
                && !version.edit.unsure
                && distinct.iter().all(|known| known.value != version.value))
        {
            distinct.push(version);
        }
    }
    distinct
}

/// Merges two copies of one record, the same in either order.
pub(super) fn merge(kind: &str, a: &Value, b: &Value) -> Value {
    if a == b {
        return a.clone();
    }
    // Between two records of an earlier version nothing tells their edits
    // apart, so one is kept whole, as that version does.
    if a.get(HISTORY).is_none() && b.get(HISTORY).is_none() {
        return if cloud_merge::compare(a, b).is_ge() {
            a
        } else {
            b
        }
        .clone();
    }
    let (mine, theirs) = (Copy::read(kind, a), Copy::read(kind, b));
    let (later, earlier) = if cloud_merge::compare(a, b).is_ge() {
        ((a, &mine), (b, &theirs))
    } else {
        ((b, &theirs), (a, &mine))
    };
    let mut history = History {
        seen: mine.history.seen.clone(),
        ..History::default()
    };
    join_seen(&mut history.seen, &theirs.history.seen);
    let mut units = Units::new();
    let edited: BTreeSet<&String> = [&mine, &theirs]
        .into_iter()
        .flat_map(|copy| copy.history.fields.keys())
        .collect();
    for unit in &edited {
        let side = |copy: &Copy| copy.versions(unit);
        let mut versions = if is_list(kind, unit) {
            surviving_item(side(&mine), &mine, side(&theirs), &theirs)
        } else {
            surviving(
                (side(&mine), &mine.history.seen),
                (side(&theirs), &theirs.history.seen),
            )
        }
        .into_iter();
        let Some(shown) = versions.next() else {
            continue;
        };
        let (shown, versions) = if is_text(kind, unit) {
            combined(shown, versions.collect(), &mut history.seen)
        } else {
            (shown, versions.collect())
        };
        if let Some(value) = shown.value {
            units.insert((*unit).clone(), value);
        }
        history.fields.insert((*unit).clone(), shown.edit);
        let rivals: Vec<Version> = versions;
        if !rivals.is_empty() {
            history.rivals.insert((*unit).clone(), rivals);
        }
    }
    // What the app itself put there gives way to any edit.
    for copy in [later.1, earlier.1] {
        for (unit, value) in &copy.units {
            if !edited.contains(unit) && !units.contains_key(unit) {
                units.insert(unit.clone(), value.clone());
            }
        }
    }
    history.deletion = merged_deletion(&mine.history, &theirs.history);
    for (row, copy) in [(later.0, later.1), (earlier.0, earlier.1)] {
        let same = History {
            rev: 0,
            ..copy.history.clone()
        };
        if copy.units == units && same == history {
            return row.clone();
        }
    }
    let mut row = unite(kind, &units, |a, b| {
        match (history.fields.get(a), history.fields.get(b)) {
            (Some(a), Some(b)) => a.newer(b),
            _ => Ordering::Equal,
        }
    });
    for key in ["id", "key"] {
        if let Some(name) = later.0.get(key) {
            row.insert(key.into(), name.clone());
        }
    }
    // A setting always has a value, null when it was cleared.
    if row.contains_key("key") {
        let value = row.entry("value").or_insert(Value::Null).clone();
        if let Ok(hash) = super::content_hash(&value) {
            row.insert("hash".into(), hash.into());
        }
    }
    // A record that is neither copy outranks both where an earlier version
    // compares whole records.
    history.rev = revision(a).max(revision(b)) + 1;
    row.insert("rev".into(), history.rev.into());
    let newest = [a, b]
        .into_iter()
        .max_by_key(|row| {
            let at = text(row, "updatedAt");
            (DateTime::parse_from_rfc3339(at).ok(), at)
        })
        .unwrap_or(a);
    row.insert("updatedAt".into(), newest["updatedAt"].clone());
    row.insert("updatedBy".into(), later.0["updatedBy"].clone());
    if let Some(deletion) = standing_deletion(&history) {
        row.insert("deletedAt".into(), deletion.edit.at.clone().into());
    }
    row.insert(HISTORY.into(), json!(history));
    Value::Object(row)
}

/// A school site's CSS or script (`contracts::SiteText`), whose edits merge
/// line by line.
fn is_text(kind: &str, unit: &str) -> bool {
    unit == "value" && kind.starts_with("preference.siteStyle.")
}

/// The writer of a merged text: not a device, but the two edits it is made
/// of, so every device that merges them writes the same one.
const MERGE: &str = "merge:";
/// The numbers its two outcomes go by: the one in use, and the one that
/// takes the older edit where both changed the same lines.
const IN_USE: u64 = 2;
const RIVAL: u64 = 1;

/// Merges the texts written unseen of each other. Lines both changed are as
/// the newest has them, and the text with the older's lines stays beside it as
/// the rival. They are compared from the app's text they were written from, as
/// no earlier version of theirs is kept: lines one of them put back to the
/// app's while the other still had them changed stay changed.
fn combined(mut shown: Version, others: Vec<Version>, seen: &mut Seen) -> (Version, Vec<Version>) {
    let mut rivals = Vec::new();
    for other in others {
        let settled = other.edit.by.starts_with(MERGE) && other.edit.n == RIVAL;
        let (Some(newer), Some(older)) = (&shown.value, &other.value) else {
            rivals.push(other);
            continue;
        };
        let text = |value: &Value, part: &str| text(value, part).to_owned();
        if settled || text(newer, "text").is_empty() || text(older, "text").is_empty() {
            rivals.push(other);
            continue;
        }
        // Both from the newer's base, whichever version of the app made it.
        let base = text(newer, "base");
        let rebased = merge_text(&text(older, "base"), &text(older, "text"), &base).text;
        let outcome = |mine: &str, theirs: &str, n: u64, by: &str, at: &str| {
            let merged = merge_text(&base, mine, theirs);
            let version = Version {
                edit: Edit {
                    by: by.to_owned(),
                    n,
                    at: at.to_owned(),
                    unsure: false,
                },
                value: Some(json!({"text": merged.text, "base": base})),
            };
            (version, merged.conflicts)
        };
        let name = [&shown.edit, &other.edit].map(|edit| format!("{}:{}", edit.by, edit.n));
        let by = super::content_hash(&json!(name))
            .map(|hash| format!("{MERGE}{}", &hash[..16]))
            .unwrap_or_else(|_| format!("{MERGE}{}", name.join("+")));
        let newer = text(newer, "text");
        let (merged, conflicts) = outcome(&newer, &rebased, IN_USE, &by, &shown.edit.at);
        if conflicts > 0 {
            rivals.push(outcome(&rebased, &newer, RIVAL, &by, &other.edit.at).0);
        }
        seen.insert(by, IN_USE);
        shown = merged;
    }
    (shown, rivals)
}

/// An item one side saw and no longer has was removed there.
fn surviving_item(
    mine: Vec<Version>,
    here: &Copy,
    theirs: Vec<Version>,
    there: &Copy,
) -> Vec<Version> {
    let gone = |versions: &[Version], other: &[Version], copy: &Copy| {
        other.is_empty()
            && versions
                .iter()
                .all(|version| has_seen(&copy.history.seen, &version.edit))
    };
    if gone(&mine, &theirs, there) || gone(&theirs, &mine, here) {
        return Vec::new();
    }
    surviving((mine, &here.history.seen), (theirs, &there.history.seen))
}

fn merged_deletion(mine: &History, theirs: &History) -> Option<Deletion> {
    let kept = |deletion: &Option<Deletion>, other: &History| {
        deletion.clone().filter(|deletion| {
            other
                .deletion
                .as_ref()
                .is_some_and(|other| other.edit.same(&deletion.edit))
                || !has_seen(&other.seen, &deletion.edit)
        })
    };
    let (a, b) = (kept(&mine.deletion, theirs), kept(&theirs.deletion, mine));
    let (a, b) = match (a, b) {
        (Some(a), Some(b)) => (a, b),
        (None, None) => match (&mine.deletion, &theirs.deletion) {
            (Some(a), Some(b)) => (a.clone(), b.clone()),
            _ => return None,
        },
        (one, other) => return one.or(other),
    };
    let (mut newer, older) = if a.edit.newer(&b.edit).is_ge() {
        (a, b)
    } else {
        (b, a)
    };
    join_seen(&mut newer.seen, &older.seen);
    Some(newer)
}

/// The newest edit a deletion did not know of.
fn missed_edit<'a>(history: &'a History, deletion: &Deletion) -> Option<&'a Edit> {
    history
        .fields
        .values()
        .chain(history.rivals.values().flatten().map(|rival| &rival.edit))
        .filter(|edit| !has_seen(&deletion.seen, edit))
        .max_by(|a, b| a.newer(b))
}

/// The deletion in force: an edit it missed and that is newer keeps the
/// record.
fn standing_deletion(history: &History) -> Option<&Deletion> {
    history.deletion.as_ref().filter(|deletion| {
        missed_edit(history, deletion).is_none_or(|edit| deletion.edit.newer(edit).is_gt())
    })
}

/// Records a local edit of `previous` into `next`, which already carries its
/// new revision, time and device. `next`'s own history is not trusted: forms
/// and restores bring back older ones.
pub(super) fn record(kind: &str, previous: Option<&Value>, next: &mut Value) {
    let restored = stored_history(next);
    if let Some(object) = next.as_object_mut() {
        object.remove(HISTORY);
    }
    let before = previous.map(|row| Copy::read(kind, row));
    let (old, mut history) = before.map_or_else(
        || (Units::new(), History::default()),
        |copy| (copy.units, copy.history),
    );
    // A restored record follows everything its old copy knew of.
    if let Some(restored) = restored {
        join_seen(&mut history.seen, &restored.seen);
    }
    let by = text(next, "updatedBy").to_owned();
    let edit = Edit {
        n: revision(next).max(history.seen.get(&by).copied().unwrap_or(0) + 1),
        at: text(next, "updatedAt").to_owned(),
        by,
        unsure: false,
    };
    let units = split(kind, next);
    for unit in old.keys().chain(units.keys()).collect::<BTreeSet<_>>() {
        if old.get(unit) == units.get(unit) {
            continue;
        }
        history.rivals.remove(unit);
        if is_list(kind, unit) && !units.contains_key(unit) {
            history.fields.remove(unit);
        } else {
            history.fields.insert(unit.clone(), edit.clone());
        }
    }
    history.seen.insert(edit.by.clone(), edit.n);
    history.deletion = None;
    if next.get("deletedAt").is_some_and(Value::is_string) {
        history.rivals.clear();
        history.deletion = Some(Deletion {
            edit,
            seen: history.seen.clone(),
        });
    }
    history.rev = revision(next);
    next[HISTORY] = json!(history);
}

/// Maps the course references of the values a record holds in conflict, as
/// its own are (`course_keys::references`).
pub(super) fn rival_values<'a>(
    row: &'a mut Value,
    unit: &str,
) -> impl Iterator<Item = &'a mut Value> {
    row.get_mut(HISTORY)
        .and_then(|history| history.get_mut("rivals"))
        .and_then(|rivals| rivals.get_mut(unit))
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(|rival| rival.get_mut("value"))
}

/// The unit name a deletion conflict goes by.
pub(super) const DELETION: &str = "deletedAt";

/// One value of a field in conflict, or whether the record stays.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    /// Names the edit, for `settle`.
    pub(crate) edit: String,
    pub(crate) by: String,
    pub(crate) at: String,
    pub(crate) value: Option<Value>,
}

/// A field two devices changed unseen of each other: the value in use, then
/// the others.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Conflict {
    pub(super) unit: String,
    pub(super) choices: Vec<Choice>,
}

fn choice(edit: &Edit, value: Option<Value>) -> Choice {
    Choice {
        edit: format!("{}:{}", edit.by, edit.n),
        by: edit.by.clone(),
        at: edit.at.clone(),
        value,
    }
}

pub(super) fn conflicts(kind: &str, row: &Value) -> Vec<Conflict> {
    if row
        .pointer("/history/rivals")
        .or_else(|| row.pointer("/history/deletion"))
        .is_none()
    {
        return Vec::new();
    }
    let copy = Copy::read(kind, row);
    let history = &copy.history;
    // One question at a time: whether the record stays comes first.
    if let Some(deletion) = &history.deletion {
        let Some(missed) =
            missed_edit(history, deletion).filter(|missed| !missed.unsure && !deletion.edit.unsure)
        else {
            return Vec::new();
        };
        let mut choices = vec![
            choice(&deletion.edit, Some(true.into())),
            choice(missed, Some(false.into())),
        ];
        if standing_deletion(history).is_none() {
            choices.reverse();
        }
        return vec![Conflict {
            unit: DELETION.into(),
            choices,
        }];
    }
    history
        .rivals
        .keys()
        .map(|unit| Conflict {
            unit: unit.clone(),
            choices: copy
                .versions(unit)
                .into_iter()
                .map(|version| choice(&version.edit, version.value))
                .collect(),
        })
        .collect()
}

/// `row` with the conflict in `unit` settled for the value `edit` names. The
/// caller stamps it as a new edit; `None` when that conflict is gone.
pub(super) fn settled(
    kind: &str,
    row: &Value,
    unit: &str,
    edit: &str,
) -> Result<Option<Value>, DataError> {
    let Some(chosen) = conflicts(kind, row)
        .into_iter()
        .find(|conflict| conflict.unit == unit)
        .and_then(|conflict| {
            conflict
                .choices
                .into_iter()
                .find(|choice| choice.edit == edit)
        })
    else {
        return Ok(None);
    };
    let mut copy = Copy::read(kind, row);
    let deleted = unit == DELETION && chosen.value == Some(true.into());
    if unit != DELETION {
        match chosen.value {
            Some(value) => copy.units.insert(unit.to_owned(), value),
            None => copy.units.remove(unit),
        };
    }
    let mut next = unite(kind, &copy.units, |a, b| {
        match (copy.history.fields.get(a), copy.history.fields.get(b)) {
            (Some(a), Some(b)) => a.newer(b),
            _ => Ordering::Equal,
        }
    });
    for key in ["id", "key", "rev", "updatedAt", "updatedBy"] {
        if let Some(value) = row.get(key) {
            next.insert(key.into(), value.clone());
        }
    }
    if deleted {
        next.insert("deletedAt".into(), row["updatedAt"].clone());
    }
    Ok(Some(Value::Object(next)))
}

/// Records the settling of `unit`, whose value may be the one already shown.
pub(super) fn record_settled(kind: &str, previous: &Value, next: &mut Value, unit: &str) {
    record(kind, Some(previous), next);
    let Some(mut history) = stored_history(next) else {
        return;
    };
    let by = text(next, "updatedBy").to_owned();
    if unit != DELETION && history.rivals.remove(unit).is_some() {
        if let Some(n) = history.seen.get(&by).copied() {
            history.fields.insert(
                unit.to_owned(),
                Edit {
                    by,
                    n,
                    at: text(next, "updatedAt").to_owned(),
                    unsure: false,
                },
            );
        }
    }
    next[HISTORY] = json!(history);
}

#[cfg(test)]
#[path = "../tests/data__edit_history.rs"]
mod tests;
