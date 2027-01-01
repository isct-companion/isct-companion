//! The person's records and settings as one Automerge document
//! (`approach/cloud-record-merge`): one flat key per field,
//! `<table>/<record id>/<field>`, whose value is its JSON text. The SQLite
//! user tables are generated from it.
//!
//! Automerge keeps causal order. Only concurrent writes compete on time.
//! A clock far ahead cannot advance unrelated commits or hide a credible peer.
//! Nothing is deleted from the document. A cleared field is `null`, and a
//! deleted record has its [`DELETED`] field set. That makes an observed delete
//! distinguishable from one concurrent with a field edit.
use crate::error::RuleError;
use crate::merge::units::{unite, Units};
use crate::workspace::fields::{Stamp, Written, HISTORY};
use crate::workspace::retention::expired;
use crate::workspace::versions::canonical_json;
use automerge::legacy::Key;
use automerge::{transaction::CommitOptions, transaction::Transactable, ReadDoc};
use automerge::{ActorId, AutoCommit, Automerge, AutomergeError, ChangeHash, ObjId, ROOT};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// Only incompatible changes to the replicated fields raise this. The
/// JSON export and each device's SQLite layout evolve independently.
pub const FORMAT: u64 = 11;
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

pub fn parse_key(key: &str) -> Option<(&str, String, &str)> {
    let (table, rest) = key.split_once('/')?;
    let (id, unit) = rest.split_once('/')?;
    Some((table, id.replace("%2F", "/").replace("%25", "%"), unit))
}

/// A document with nothing in it but its format, the same on every device.
pub fn new() -> Result<AutoCommit, RuleError> {
    let actor = ActorId::from(format!("isct-companion:{FORMAT}").as_bytes());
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
    check_format(&doc)?;
    Ok(doc)
}

pub fn check_format(doc: &AutoCommit) -> Result<(), RuleError> {
    match format(doc)? {
        FORMAT => Ok(()),
        found => Err(RuleError::compatibility(format!(
            "the user document has format {found}; this app reads {FORMAT}"
        ))),
    }
}

/// JSON snapshots only carry the known tables. The Automerge file itself
/// keeps future records intact and can still be synced by this client.
pub fn check_export(doc: &AutoCommit) -> Result<(), RuleError> {
    use crate::workspace::backup::USER_BACKUP_TABLES;
    check_format(doc)?;
    for key in doc.keys(ROOT) {
        if key == FORMAT_KEY {
            continue;
        }
        let Some((table, _, _)) = parse_key(&key) else {
            return Err(RuleError::compatibility("unknown document field"));
        };
        if table != DEVICES && table != SETTINGS && !USER_BACKUP_TABLES.contains(&table) {
            return Err(RuleError::compatibility(format!("cannot export table {table}")));
        }
    }
    Ok(())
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
    heads_version(doc.get_heads())
}

fn heads_version(mut heads: Vec<ChangeHash>) -> String {
    heads.sort_unstable();
    let mut hash = Sha256::new();
    for head in heads {
        hash.update(head.0);
    }
    ChangeHash(hash.finalize().into()).to_string()
}

/// The tables `doc` got edits of since `before`, its heads then. Automerge's
/// `diff` tells what changed of the value it would show itself, and so misses
/// an edit that only changes which value shows here ([`read`]).
pub fn tables_since(doc: &mut AutoCommit, before: &[ChangeHash]) -> BTreeSet<String> {
    let changes = doc.get_changes(before);
    let edited = changes.iter().flat_map(|change| change.decode().operations);
    edited
        .filter_map(|edit| match edit.key {
            Key::Map(key) => Some(parse_key(&key)?.0.to_owned()),
            Key::Seq(_) => None,
        })
        .collect()
}

/// One value written to a field: null when it was cleared.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub value: Value,
    /// When and on which device.
    pub at: Stamp,
    actor: ActorId,
    hash: ChangeHash,
    ahead: bool,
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
        *at != Stamp::default() && (table != "session_records" || !at.by_conversion())
    };
    written(a)
        .cmp(&written(b))
        .then_with(|| b.ahead.cmp(&a.ahead))
        .then_with(|| a.at.cmp(&b.at))
        .then_with(|| a.value.to_string().cmp(&b.value.to_string()))
        .then_with(|| a.actor.cmp(&b.actor))
}

/// Allow ordinary clock drift when ranking concurrent writes.
pub fn ahead(ms: i64, now: DateTime<Utc>) -> bool {
    ms > now.timestamp_millis().saturating_add(5 * 60 * 1000)
}

/// An edit superseded by a causal successor is absent from get_all, regardless of time.
pub fn read(doc: &mut AutoCommit, now: DateTime<Utc>, key: &str) -> Result<Vec<Edit>, RuleError> {
    read_field(doc.document(), now, key)
}

fn read_field(doc: &Automerge, now: DateTime<Utc>, key: &str) -> Result<Vec<Edit>, RuleError> {
    let table = key.split('/').next().unwrap_or_default();
    let mut edits = Vec::new();
    for (value, op) in doc.get_all(ROOT, key)? {
        let Some(hash) = doc.hash_for_opid(&op) else {
            return Err(RuleError::corrupt("missing edit in the user document"));
        };
        let (Some(text), ObjId::Id(_, actor, _)) = (value.as_str(), op) else {
            return Err(RuleError::corrupt(format!("the user document cannot read {key}")));
        };
        let change = doc
            .get_change_meta_by_hash(&hash)
            .ok_or_else(|| RuleError::corrupt("missing change in the user document"))?;
        let (_, by) = Origin::of(change.message.as_deref().unwrap_or_default());
        edits.push(Edit {
            value: serde_json::from_str(text)?,
            at: Stamp(change.timestamp, 0, by.to_owned()),
            actor,
            hash,
            ahead: ahead(change.timestamp, now),
        });
    }
    edits.sort_by(|a, b| later(table, b, a));
    Ok(edits)
}

#[derive(Clone, Debug, Default)]
pub struct Record(pub BTreeMap<String, Edit>, bool);

/// Read one record by encoded prefix, or all records in the table.
pub fn select(
    doc: &mut AutoCommit,
    table: &str,
    id: Option<&str>,
    now: DateTime<Utc>,
) -> Result<BTreeMap<String, Record>, RuleError> {
    let prefix = id.map_or_else(|| format!("{table}/"), |id| field_key(table, id, ""));
    let end = format!("{}0", &prefix[..prefix.len() - 1]);
    let doc = doc.document();
    let mut found = BTreeMap::<String, Record>::new();
    for entry in doc.map_range(ROOT, prefix..end) {
        let Some((_, name, unit)) = parse_key(entry.key.as_ref()) else {
            continue;
        };
        if let Some(edit) = read_field(doc, now, entry.key.as_ref())?.into_iter().next() {
            found
                .entry(name)
                .or_default()
                .0
                .insert(unit.to_owned(), edit);
        }
    }
    for (name, record) in &mut found {
        record.resolve_deletion(doc, table, std::slice::from_ref(name))?;
    }
    Ok(found)
}

pub fn records_at(
    doc: &mut AutoCommit,
    table: &str,
    now: DateTime<Utc>,
) -> Result<BTreeMap<String, Record>, RuleError> {
    select(doc, table, None, now)
}

#[cfg(test)]
pub(crate) fn records(
    doc: &mut AutoCommit,
    table: &str,
) -> Result<BTreeMap<String, Record>, RuleError> {
    records_at(doc, table, DateTime::<Utc>::MAX_UTC)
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

    /// A delete covers observed edits even on a slow clock. Only unseen writes race it.
    pub fn resolve_deletion(
        &mut self,
        doc: &Automerge,
        table: &str,
        ids: &[String],
    ) -> Result<(), RuleError> {
        let Some(deletion) = self.deletion() else {
            self.1 = false;
            return Ok(());
        };
        let mut deleted = true;
        for (unit, edit) in &self.0 {
            if unit == DELETED || edit.hash == deletion.hash {
                continue;
            }
            // Whether the change `by` had seen what `target` wrote to the field.
            let seen = |key: &str, by: ChangeHash, target: ChangeHash| {
                for id in ids {
                    let held = doc.get_all_at(ROOT, field_key(table, id, key), [by])?;
                    let mut held = held.iter();
                    if held.any(|(_, op)| doc.hash_for_opid(op) == Some(target)) {
                        return Ok::<_, RuleError>(true);
                    }
                }
                Ok(false)
            };
            if seen(unit, deletion.hash, edit.hash)? {
                continue;
            }
            if seen(DELETED, edit.hash, deletion.hash)?
                || (!edit.ahead, &edit.at) > (!deletion.ahead, &deletion.at)
            {
                deleted = false;
                break;
            }
        }
        self.1 = deleted;
        Ok(())
    }

    pub fn deleted_at(&self) -> Option<&str> {
        self.deletion().filter(|_| self.1)?.value.as_str()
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
/// changed. Wall time is descriptive and cannot advance another device’s clock.
pub fn write(
    doc: &mut AutoCommit,
    changes: impl IntoIterator<Item = (String, Value)>,
    now: DateTime<Utc>,
    device: &str,
    origin: Origin,
) -> Result<(), RuleError> {
    let at = now.timestamp_millis();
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
    let known = read(doc, DateTime::<Utc>::MAX_UTC, &key)?;
    if known.first().is_none_or(|known| known.value != name) {
        doc.put(ROOT, key, canonical_json(&json!(name))?)?;
        doc.commit_with(CommitOptions::default().with_time(0));
    }
    Ok(())
}

mod recovery;
pub use recovery::{recovery_points, state_at, Point};

#[cfg(test)]
#[path = "../tests/merge__document.rs"]
mod tests;
