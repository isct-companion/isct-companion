//! The person's records and settings as one Automerge document
//! (`approach/cloud-record-merge`): one flat key per field,
//! `<table>/<record id>/<field>`, whose value is its JSON text. The SQLite
//! user tables are generated from it.
//!
//! Automerge keeps the changes, what each had seen, and every value of a key
//! that no other edit had seen when it was written. Which of those shows is
//! decided here: the one recorded later. A commit's time is therefore past
//! every time the document holds, so an edit that saw another is always the
//! later, whatever the two clocks say.
//!
//! Nothing is deleted from the document. A cleared field is `null`, and a
//! deleted record has its [`DELETED`] field set, compared by time like any
//! edit: Automerge's own delete loses to any edit it had not seen, however
//! old, and leaves no time to compare.
use crate::error::RuleError;
use crate::merge::units::{unite, Units};
use crate::workspace::backup::BACKUP_SCHEMA_VERSION;
use crate::workspace::fields::{Stamp, Written, HISTORY};
use crate::workspace::retention::expired;
use crate::workspace::versions::canonical_json;
use automerge::{transaction::CommitOptions, transaction::Transactable, ReadDoc};
use automerge::{ActorId, AutoCommit, AutomergeError, ChangeHash, ObjId, ROOT};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

/// The document format this version reads and writes, counted with the
/// backups it replaced. A later one that this version must not merge raises it.
pub const FORMAT: u64 = BACKUP_SCHEMA_VERSION;
const FORMAT_KEY: &str = "format";

/// A record's field that says when it was deleted, or null once it is back.
pub const DELETED: &str = "deletedAt";

/// The table of the settings, whose record ids are their keys.
pub const SETTINGS: &str = "settings";

/// The table of the names people gave their devices.
const DEVICES: &str = "devices";

/// How a change came to be. Its message is this and the id of its device.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Origin {
    Edit,
    /// The restore of an earlier state, which is an edit too.
    Restore,
    /// Converted from older data (`merge::old_copy`).
    Converted,
}

impl Origin {
    const PREFIXES: [(Self, &str); 2] = [(Self::Restore, "restore "), (Self::Converted, "old ")];

    pub(super) fn message(self, device: &str) -> String {
        let prefix = Self::PREFIXES.iter().find(|(origin, _)| *origin == self);
        format!("{}{device}", prefix.map_or("", |(_, prefix)| prefix))
    }

    fn of(message: &str) -> (Self, &str) {
        let prefixed = |(origin, prefix)| Some((origin, message.strip_prefix(prefix)?));
        let found = Self::PREFIXES.into_iter().find_map(prefixed);
        found.unwrap_or((Self::Edit, message))
    }
}

/// How close together edits are one recovery point.
const POINT_WINDOW_MS: i64 = 5 * 60 * 1000;

impl From<AutomergeError> for RuleError {
    fn from(error: AutomergeError) -> Self {
        Self::corrupt(format!("the user document: {error}"))
    }
}

/// `<table>/<id>/<unit>`. An id may hold a slash; a table never does.
pub fn field_key(table: &str, id: &str, unit: &str) -> String {
    let id = id.replace('%', "%25").replace('/', "%2F");
    format!("{table}/{id}/{unit}")
}

fn parse_key(key: &str) -> Option<(&str, String, &str)> {
    let (table, rest) = key.split_once('/')?;
    let (id, unit) = rest.split_once('/')?;
    Some((table, id.replace("%2F", "/").replace("%25", "%"), unit))
}

/// A document with nothing in it but its format, the same on every device.
pub fn new() -> Result<AutoCommit, RuleError> {
    let actor = ActorId::from(&b"isct-companion:11"[..]);
    let mut doc = with_actor(actor)?;
    doc.put(ROOT, FORMAT_KEY, FORMAT.to_string())?;
    doc.commit_with(CommitOptions::default().with_time(0));
    // Later edits are another actor's: this one's are the same everywhere.
    Ok(doc.fork())
}

pub(super) fn with_actor(actor: ActorId) -> Result<AutoCommit, RuleError> {
    Ok(AutoCommit::new().fork_with_options(automerge::ForkOptions::default().actor(actor))?)
}

pub fn load(bytes: &[u8]) -> Result<AutoCommit, RuleError> {
    let doc = AutoCommit::load(bytes)?;
    match format(&doc)? {
        FORMAT => Ok(doc),
        found => Err(RuleError::compatibility(format!(
            "the user document has format {found}; this app reads {FORMAT}"
        ))),
    }
}

/// The format `doc` was written at; the newest, when devices disagree.
pub fn format(doc: &AutoCommit) -> Result<u64, RuleError> {
    doc.get_all(ROOT, FORMAT_KEY)?
        .iter()
        .filter_map(|(value, _)| value.as_str()?.parse().ok())
        .max()
        .ok_or_else(|| RuleError::corrupt("the file is not a user document"))
}

/// What a document holds, told from any other: the hash of its latest changes.
pub fn version(doc: &mut AutoCommit) -> String {
    let mut heads = doc.get_heads();
    heads.sort_unstable();
    let mut hash = Sha256::new();
    for head in heads {
        hash.update(head.0);
    }
    ChangeHash(hash.finalize().into()).to_string()
}

/// One value written to a field: null when it was cleared.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub value: Value,
    /// When and on which device.
    pub at: Stamp,
    actor: ActorId,
}

/// Which of two edits of one field of `table` shows: the one recorded later;
/// at the same time, by device, value and actor. The value comes before the
/// actor because two devices can work out different lessons for the records
/// of one old class: all of them then name the same one. In a session record
/// (slotledger `7crxyp`), what the person wrote holds over what the
/// conversion of the old format worked out (`Stamp::by_conversion`),
/// whatever their times.
fn later(table: &str, a: &Edit, b: &Edit) -> Ordering {
    let written = |Edit { at, .. }: &Edit| {
        table != "session_records" || (*at != Stamp::default() && !at.by_conversion())
    };
    written(a)
        .cmp(&written(b))
        .then_with(|| a.at.cmp(&b.at))
        .then_with(|| a.value.to_string().cmp(&b.value.to_string()))
        .then_with(|| a.actor.cmp(&b.actor))
}

/// When each change of a document was recorded, read once for many fields.
pub struct Times(HashMap<ChangeHash, Stamp>);

impl Times {
    pub fn of(doc: &mut AutoCommit) -> Self {
        let stamps = doc.get_changes_meta(&[]).into_iter().map(|change| {
            let (_, by) = Origin::of(change.message.as_deref().unwrap_or_default());
            (change.hash, Stamp(change.timestamp, 0, by.to_owned()))
        });
        Self(stamps.collect())
    }

    fn latest(&self) -> i64 {
        self.0.values().map(|at| at.0).max().unwrap_or(0)
    }
}

/// The values of the field `key`, the one that shows first. Several are edits
/// of it that had not seen each other. Every field is read through here.
pub fn read(doc: &AutoCommit, times: &Times, key: &str) -> Result<Vec<Edit>, RuleError> {
    let table = key.split('/').next().unwrap_or_default();
    let mut edits = Vec::new();
    for (value, op) in doc.get_all(ROOT, key)? {
        let at = doc.hash_for_opid(&op).and_then(|hash| times.0.get(&hash));
        let (Some(text), Some(at), ObjId::Id(_, actor, _)) = (value.as_str(), at, op) else {
            return Err(RuleError::corrupt(format!("the user document cannot read {key}")));
        };
        edits.push(Edit {
            value: serde_json::from_str(text)?,
            at: at.clone(),
            actor,
        });
    }
    edits.sort_by(|a, b| later(table, b, a));
    Ok(edits)
}

/// The fields whose edits had not seen each other and differ, each with its
/// values, the one that shows first.
pub fn unseen_edits(doc: &mut AutoCommit) -> Result<Vec<(String, Vec<Edit>)>, RuleError> {
    let times = Times::of(doc);
    let mut found = Vec::new();
    for key in doc.keys(ROOT) {
        if parse_key(&key).is_none() {
            continue;
        }
        let mut edits = read(doc, &times, &key)?;
        let mut values: Vec<Value> = Vec::new();
        edits.retain(|edit| {
            // What a device started with (time 0) is no one's edit.
            let new = edit.at.0 > 0 && !values.contains(&edit.value);
            if new {
                values.push(edit.value.clone());
            }
            new
        });
        if edits.len() > 1 {
            found.push((key, edits));
        }
    }
    Ok(found)
}

/// One record of the document: the edit of each field that shows, cleared
/// ones included.
#[derive(Clone, Debug, Default)]
pub struct Record(pub BTreeMap<String, Edit>);

/// The records of each table, by id.
pub type Records = BTreeMap<String, BTreeMap<String, Record>>;

/// Reads the records of `table`, or of every table.
pub fn records(doc: &mut AutoCommit, table: Option<&str>) -> Result<Records, RuleError> {
    let times = Times::of(doc);
    let mut found = Records::new();
    for key in doc.keys(ROOT) {
        let Some((of, id, unit)) = parse_key(&key) else {
            continue;
        };
        if table.is_some_and(|table| table != of) {
            continue;
        }
        let Some(edit) = read(doc, &times, &key)?.into_iter().next() else {
            continue;
        };
        let record = found.entry(of.to_owned()).or_default().entry(id);
        record.or_default().0.insert(unit.to_owned(), edit);
    }
    Ok(found)
}

impl Record {
    /// Takes in another name of the same record: a course can be known by one
    /// id on one device and by another elsewhere.
    pub fn join(&mut self, table: &str, other: Record) {
        for (unit, edit) in other.0 {
            match self.0.get(&unit) {
                Some(held) if later(table, held, &edit).is_ge() => {}
                _ => {
                    self.0.insert(unit, edit);
                }
            }
        }
    }

    fn deletion(&self) -> Option<&Edit> {
        self.0.get(DELETED).filter(|edit| edit.value.is_string())
    }

    /// A deletion holds until a field is written after it: the edit of a
    /// device that did not know of it keeps the record when it is the later.
    pub fn deleted_at(&self) -> Option<&str> {
        let deletion = self.deletion()?;
        let edited = self.0.iter().filter(|(unit, _)| *unit != DELETED);
        let written = edited.map(|(_, edit)| &edit.at).max();
        written
            .is_none_or(|written| *written <= deletion.at)
            .then(|| deletion.value.as_str())
            .flatten()
    }

    /// The fields that are not cleared.
    pub fn units(&self) -> Units {
        let shown = self
            .0
            .iter()
            .filter(|(unit, edit)| *unit != DELETED && !edit.value.is_null());
        shown
            .map(|(unit, edit)| (unit.clone(), edit.value.clone()))
            .collect()
    }

    /// When each field was written, and the record deleted.
    pub fn written(&self) -> Written {
        let deleted = self.deleted_at().and(self.deletion());
        Written {
            deleted: deleted.map(|edit| edit.at.clone()),
            fields: self
                .0
                .iter()
                .filter(|(unit, _)| *unit != DELETED)
                .map(|(unit, edit)| (unit.clone(), edit.at.clone()))
                .collect(),
        }
    }

    /// When each field was written and the record deleted, as a readable copy
    /// says it of its revision `rev` (`merge::old_copy`): what it leaves out
    /// was cleared, or was never there.
    pub fn history(&self, rev: u64) -> Value {
        let deletion = self.0.get(DELETED);
        let deletion = deletion.map(|edit| json!({"at": edit.at, "deleted": edit.value}));
        json!({"rev": rev, "fields": self.written().fields, "deletion": deletion})
    }

    /// The record as a row of its table, or of the settings when `kind` is a
    /// setting's key: its content, its deletion and its latest edit. The
    /// store gives it its id and revision.
    pub fn row(&self, kind: &str) -> Map<String, Value> {
        let at = |unit: &str| self.0.get(unit).map(|edit| edit.at.clone());
        let mut row = unite(kind, &self.units(), |unit| at(unit).unwrap_or_default());
        let latest = self.0.values().map(|edit| &edit.at).max();
        let Stamp(ms, _, by) = latest.cloned().unwrap_or_default();
        row.insert("updatedAt".into(), time(ms).into());
        // No device wrote what every one starts with.
        let by = if by.is_empty() { "default".into() } else { by };
        row.insert("updatedBy".into(), by.into());
        if let Some(deleted) = self.deleted_at() {
            row.insert(DELETED.into(), deleted.into());
        }
        // The class-session rules read when each field was written.
        if kind == "session_records" {
            row.insert(HISTORY.into(), json!({"fields": self.written().fields}));
        }
        row
    }
}

/// A recorded time as rows show it.
pub fn time(ms: i64) -> String {
    let at = DateTime::from_timestamp_millis(ms).unwrap_or(DateTime::UNIX_EPOCH);
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Commits one edit made on `device`: the new values of the fields it
/// changed. It is recorded at `now`, or just after the latest edit the
/// document holds.
pub fn write(
    doc: &mut AutoCommit,
    changes: impl IntoIterator<Item = (String, Value)>,
    now: DateTime<Utc>,
    device: &str,
    origin: Origin,
) -> Result<(), RuleError> {
    let at = now.timestamp_millis().max(Times::of(doc).latest() + 1);
    for (key, value) in changes {
        let text = canonical_json(&value)?;
        // Automerge writes nothing where a key shows the value already, but
        // an edit that keeps a value decides it too.
        if doc
            .get(ROOT, &key)?
            .is_some_and(|(held, _)| held.as_str() == Some(&text))
        {
            doc.delete(ROOT, &key)?;
        }
        doc.put(ROOT, key, text)?;
    }
    doc.commit_with(
        CommitOptions::default()
            .with_time(at)
            .with_message(origin.message(device)),
    );
    Ok(())
}

/// Records what the person calls `device`, for the list of recovery points.
/// It is no edit of theirs, so it has no time.
pub fn name_device(doc: &mut AutoCommit, device: &str, name: &str) -> Result<(), RuleError> {
    let key = field_key(DEVICES, device, "name");
    let times = Times::of(doc);
    let known = read(doc, &times, &key)?;
    if known.first().is_none_or(|known| known.value != name) {
        doc.put(ROOT, key, canonical_json(&json!(name))?)?;
        doc.commit_with(CommitOptions::default().with_time(0));
    }
    Ok(())
}

/// A state a person can go back to (`state_at`).
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub at: DateTime<Utc>,
    /// The name of the device of its last edit, or its id.
    pub device: String,
}

/// The states before the one the document holds, newest first: the last edit
/// of each run of edits, and what each restore replaced, thinned out as they
/// age (`workspace::retention`). What was converted from an older format is
/// one state; how it came to be is not known.
pub fn recovery_points(doc: &mut AutoCommit, now: DateTime<Utc>) -> Result<Vec<Point>, RuleError> {
    let mut edits = Vec::new();
    let mut converted = None;
    for change in doc.get_changes_meta(&[]) {
        let Some(message) = change.message.as_deref() else {
            continue;
        };
        let (origin, by) = Origin::of(message);
        let edit = (change.timestamp, by.to_owned(), origin);
        if origin == Origin::Converted {
            converted = converted.max(Some(edit).filter(|edit| edit.0 > 0));
        } else {
            edits.push(edit);
        }
    }
    edits.extend(converted);
    edits.sort_unstable();
    let mut points: Vec<(i64, String)> = Vec::new();
    let mut opened = 0;
    for (at, by, origin) in edits {
        match points.last_mut() {
            Some(last) if origin != Origin::Restore && at - opened < POINT_WINDOW_MS => {
                *last = (at, by);
            }
            _ => {
                opened = at;
                points.push((at, by));
            }
        }
    }
    // The newest is what the document holds now.
    points.pop();
    points.reverse();
    let dates: Vec<String> = points.iter().map(|(at, _)| time(*at)).collect();
    let expired = expired(dates.iter().map(String::as_str), now);
    let names = records(doc, Some(DEVICES))?
        .remove(DEVICES)
        .unwrap_or_default();
    let named = |id: &str| {
        names
            .get(id)?
            .0
            .get("name")?
            .value
            .as_str()
            .map(str::to_owned)
    };
    Ok(points
        .into_iter()
        .enumerate()
        .filter(|(index, _)| !expired.contains(index))
        .filter_map(|(_, (at, by))| {
            Some(Point {
                at: DateTime::from_timestamp_millis(at)?,
                device: named(&by).unwrap_or(by),
            })
        })
        .collect())
}

/// The document as of `at`: the edits recorded by then, and everything
/// converted from older data, whenever its device converted it.
pub fn state_at(doc: &mut AutoCommit, at: DateTime<Utc>) -> Result<AutoCommit, RuleError> {
    let mut past = AutoCommit::new();
    past.apply_changes(doc.get_changes(&[]).into_iter().filter(|change| {
        change.timestamp() <= at.timestamp_millis()
            || change
                .message()
                .is_some_and(|message| Origin::of(message).0 == Origin::Converted)
    }))?;
    Ok(past)
}

#[cfg(test)]
#[path = "../tests/merge__document.rs"]
mod tests;
