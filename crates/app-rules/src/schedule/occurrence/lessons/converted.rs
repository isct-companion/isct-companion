//! What the conversion of the old session format writes (slotledger
//! `7crxyp`): the record each old input makes, with the id that input gives
//! it and the times the person wrote and cleared it, and a removed record for
//! an old input the person took back before converting. Every device
//! converting the same old rows writes the same records.
//!
//! The conversion supports devices upgrading soon after one another; using an
//! old version on and on beside a new one is not supported. It reads each old
//! input once. Nothing it writes outranks an edit of the person's: a record's
//! fields keep the person's own times; the lesson it works out for a record,
//! and the old rows and dates it retires, are written at the time just after
//! the old input's own (`conversion_time`), marked as no one's edit.
use super::legacy::{old_field, Converted, Origin};
use crate::error::RuleError;
use crate::schedule::session_diff::{record_content, record_from_row, Delta, Record, Stamp};
use crate::workspace::contracts::ScheduleChange;
use crate::workspace::fields::CONVERSION_MARK;
use crate::workspace::records::not_deleted;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// What a stored row says of its writes, as a merge reads it
/// (`merge::edit_history::written`): when each unit was last written, a
/// cleared one included, and when the row was deleted, if it stands deleted.
#[derive(Clone, Debug, Default)]
pub struct StoredHistory {
    pub fields: BTreeMap<String, Stamp>,
    pub deleted: Option<Stamp>,
}

/// An old row as the store holds it, with its write history.
pub type StoredRow = (Value, StoredHistory);

/// The stored rows of the old format, deleted ones included, with their
/// write history. A row missing here is read from the workspace, without
/// write history.
#[derive(Debug, Default)]
pub struct LegacyRows {
    pub schedule_overrides: Vec<StoredRow>,
    pub course_overrides: Vec<StoredRow>,
}

/// The time the conversion writes at, from `after`, the latest write of what
/// it reads or retires: just after it, so any later edit outranks it, and
/// marked as no one's edit (`fields::by_conversion`), so a removal of the
/// person's is told apart from the conversion's and a lesson the person
/// chose outranks one the conversion worked out.
pub fn conversion_time(after: &Stamp) -> Stamp {
    Stamp(after.0, after.1, format!("{}{CONVERSION_MARK}", after.2))
}

fn by_conversion(at: &Stamp) -> bool {
    crate::workspace::fields::by_conversion(&at.2)
}

/// The old rows a conversion reads its records' ids and write times from.
pub(super) struct Stored<'a> {
    workspace: &'a Value,
    stored: &'a LegacyRows,
    /// The session records the workspace holds: when the person last edited
    /// each, none for a removed one.
    known: BTreeMap<String, Option<Stamp>>,
}

impl<'a> Stored<'a> {
    pub(super) fn new(workspace: &'a Value, stored: &'a LegacyRows) -> Self {
        let rows = workspace["sessionRecords"].as_array().into_iter().flatten();
        let edited = |record: Record| {
            let times = record.written.into_values();
            times
                .filter(|at| !by_conversion(at))
                .max()
                .unwrap_or_default()
        };
        let known = rows
            .filter_map(|row| {
                let id = row["id"].as_str()?.to_owned();
                let live = not_deleted(row)
                    .then(|| record_from_row(row).ok())
                    .flatten()
                    .map(|(_, _, record)| edited(record));
                Some((id, live))
            })
            .collect();
        Self {
            workspace,
            stored,
            known,
        }
    }

    /// The live old row of the session change `key`, and its write history.
    fn change(&self, key: &str) -> Option<(&Value, Option<&StoredHistory>)> {
        let live = |row: &Value| row["targetKey"].as_str() == Some(key) && not_deleted(row);
        let view = self.workspace["scheduleOverrides"].as_array();
        let mut stored = self.stored.schedule_overrides.iter();
        stored
            .find(|(row, _)| live(row))
            .map(|(row, history)| (row, Some(history)))
            .or_else(|| {
                let mut rows = view.into_iter().flatten();
                rows.find(|row| live(row)).map(|row| (row, None))
            })
    }

    /// The course's own overlay row, which lists its added dates.
    fn overlay(&self, course: &str) -> Option<&StoredRow> {
        self.stored
            .course_overrides
            .iter()
            .find(|(row, _)| row["courseId"].as_str() == Some(course) && not_deleted(row))
    }

    /// What names the old input `origin` on every device: its row's id, and
    /// the date of an added one.
    fn identity(&self, origin: &Origin) -> String {
        let id = |row: Option<&Value>| row.and_then(|row| row["id"].as_str()).map(str::to_owned);
        match origin {
            Origin::Change { key } => {
                let row = self.change(key).map(|(row, _)| row);
                changed(&id(row).unwrap_or_else(|| key.clone()))
            }
            Origin::Added { course, date } => {
                let row = self.overlay(course).map(|(row, _)| row);
                added(&id(row).unwrap_or_else(|| course.clone()), date)
            }
        }
    }

    /// The old row of `origin`, and its write history where this device
    /// holds it.
    fn row(&self, origin: &Origin) -> Option<(&Value, Option<&StoredHistory>)> {
        match origin {
            Origin::Change { key } => self.change(key),
            Origin::Added { course, .. } => self
                .overlay(course)
                .map(|(row, history)| (row, Some(history))),
        }
    }

    /// When the person wrote or cleared the `unit` of a record `origin`
    /// makes: its field's own time in the old row, or the row's latest write
    /// (an added date's, for every unit of its lesson).
    fn written(origin: &Origin, history: &StoredHistory, unit: &str) -> Option<Stamp> {
        let field = match origin {
            Origin::Change { .. } => old_field(unit).map(str::to_owned),
            Origin::Added { date, .. } => Some(format!("extraClasses/{date}")),
        };
        field
            .and_then(|field| history.fields.get(&field))
            .or_else(|| history.fields.values().max())
            .cloned()
    }

    /// The record one old input makes (`Converted`). A unit it holds keeps
    /// when the person wrote it; one its old change cleared keeps when they
    /// cleared it. The lesson it names is the one this device's meetings
    /// place the old input on: no edit of the person's, written at the
    /// conversion's time and listed under `placed`, so that devices whose
    /// meetings placed it on different lessons leave the choice to the
    /// person (`UserEdits::placed`).
    pub(super) fn record(&self, course: &str, one: &Converted) -> Result<Value, RuleError> {
        let record = Record {
            target: one.target,
            delta: one.delta.clone(),
            at: Stamp::default(),
            written: BTreeMap::new(),
            placed: Default::default(),
        };
        let mut row = record_content(course, &record)?;
        let mut fields = BTreeMap::<String, Stamp>::new();
        let found = self.row(&one.origin);
        let mut latest = Stamp::default();
        if let Some((_, Some(history))) = found {
            for unit in Delta::units().filter(|unit| *unit != "nearby") {
                let held = one.delta.has_unit(unit);
                let cleared = !held
                    && matches!(one.origin, Origin::Change { .. })
                    && old_field(unit).is_some_and(|field| history.fields.contains_key(field));
                if held || cleared {
                    let at = Self::written(&one.origin, history, unit);
                    fields.extend(at.map(|at| (unit.to_owned(), at)));
                }
            }
            latest = history.fields.values().max().cloned().unwrap_or_default();
        }
        let placed = conversion_time(fields.values().max().unwrap_or(&latest));
        let lesson = serde_json::to_string(&one.target)?;
        row["placed"] = json!([lesson]);
        fields.insert(format!("placed/{lesson}"), placed.clone());
        for unit in ["courseId", "target", "nearby"] {
            if row.get(unit).is_some() {
                fields.insert(unit.into(), placed.clone());
            }
        }
        row["id"] = record_id(&self.identity(&one.origin))?.into();
        let (updated_at, updated_by) = found
            .map(|(old, _)| (old["updatedAt"].clone(), old["updatedBy"].clone()))
            .filter(|(at, _)| at.is_string())
            .unwrap_or_else(|| (epoch().into(), "".into()));
        row["updatedAt"] = updated_at;
        row["updatedBy"] = updated_by;
        row["rev"] = 1.into();
        row["source"] = json!({"provider": "manual"});
        row["history"] = json!({"rev": 1, "fields": stamps(&fields)});
        Ok(row)
    }

    /// A pre-upgrade change can reach this device after its date was
    /// converted. Only the exact record made from that date can place it.
    pub(super) fn converted_date(
        &self,
        course: &str,
        key: &str,
    ) -> Result<Option<String>, RuleError> {
        let Some(date) = key
            .strip_prefix(course)
            .and_then(|s| s.strip_prefix("-extra-"))
        else {
            return Ok(None);
        };
        let Some((row, history)) = self.overlay(course) else {
            return Ok(None);
        };
        if !history
            .fields
            .get(&format!("extraClasses/{date}"))
            .is_some_and(by_conversion)
        {
            return Ok(None);
        }
        record_id(&added(row["id"].as_str().unwrap_or(course), date)).map(Some)
    }

    /// A removed record for each old input the person took back before
    /// converting: a session row they deleted, and a class date they took
    /// out of a course's `extraClasses`. Another device converting its copy
    /// of the input makes a record of the same id, which the removal
    /// outranks where it is the later. A removal the conversion made is no
    /// one's (`conversion_time`).
    pub(super) fn withdrawn(&self, retire: &mut BTreeSet<String>) -> Result<Vec<Value>, RuleError> {
        let mut removed = Vec::new();
        let mut dates = BTreeMap::new();
        for (row, history) in &self.stored.course_overrides {
            let (Some(id), Some(course)) = (row["id"].as_str(), row["courseId"].as_str()) else {
                continue;
            };
            let listed = row["extraClasses"].as_array();
            for (unit, at) in &history.fields {
                let Some(date) = unit.strip_prefix("extraClasses/") else {
                    continue;
                };
                let still = listed
                    .into_iter()
                    .flatten()
                    .any(|item| item.as_str() == Some(date));
                if still || by_conversion(at) {
                    continue;
                }
                dates.insert(format!("{course}-extra-{date}"), (course, at));
                removed.extend(self.removal(&added(id, date), course, at, None)?);
            }
        }
        // A date takes its dependent change with it, even if the conversion
        // already retired the old row. The row still gives us the exact id.
        for (row, history) in &self.stored.schedule_overrides {
            let (Some(id), Some(key)) = (row["id"].as_str(), row["targetKey"].as_str()) else {
                continue;
            };
            let date = dates.get(key).copied();
            let deleted = history.deleted.as_ref().filter(|at| !by_conversion(at));
            if date.is_none() && deleted.is_none() {
                continue;
            }
            if !serde_json::from_value::<ScheduleChange>(row.clone())
                .is_ok_and(|change| change.names_session())
            {
                continue;
            }
            if let Some((course, at)) = date {
                retire.insert(key.to_owned());
                if deleted.is_none_or(|later| later <= at) {
                    removed.extend(self.removal(&changed(id), course, at, None)?);
                    continue;
                }
            }
            let course = row["courseId"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| self.course_of(key));
            if let (Some(course), Some(at)) = (course, deleted) {
                let when = row["deletedAt"].as_str().map(str::to_owned);
                removed.extend(self.removal(&changed(id), &course, at, when)?);
            }
        }
        Ok(removed)
    }

    /// The removed record of the old input `source`, removed at `at`; none
    /// where its record is removed already, or the person edited it since.
    fn removal(
        &self,
        source: &str,
        course: &str,
        at: &Stamp,
        deleted: Option<String>,
    ) -> Result<Option<Value>, RuleError> {
        let id = record_id(source)?;
        match self.known.get(&id) {
            Some(None) => return Ok(None),
            Some(Some(edited)) if edited >= at => return Ok(None),
            _ => {}
        }
        let deleted = deleted.unwrap_or_else(|| civil_time(at));
        Ok(Some(json!({
            "id": id,
            "courseId": course,
            // Never written: any record's own lesson outranks it.
            "target": {},
            "rev": 1,
            "updatedAt": deleted,
            "updatedBy": at.2,
            "deletedAt": deleted,
            "source": {"provider": "manual"},
            "history": {
                "rev": 1,
                "fields": {},
                "deletion": {"at": [at.0, at.1, at.2], "deleted": deleted},
            },
        })))
    }

    /// The course whose sessions an old change's key names.
    fn course_of(&self, key: &str) -> Option<String> {
        let courses = self.workspace["courses"].as_array().into_iter().flatten();
        courses
            .filter_map(|course| course["id"].as_str())
            .filter(|id| {
                ["-weekly-", "-extra-"]
                    .iter()
                    .any(|kind| key.starts_with(&format!("{id}{kind}")))
            })
            .max_by_key(|id| id.len())
            .map(str::to_owned)
    }
}

fn changed(row: &str) -> String {
    format!("schedule_overrides/{row}")
}

fn added(row: &str, date: &str) -> String {
    format!("course_overrides/{row}/{date}")
}

/// The id of the record the old input `source` makes, on every device and
/// over any timetable: from that input alone.
fn record_id(source: &str) -> Result<String, RuleError> {
    let hash = crate::workspace::versions::content_hash(&json!(["session-record", source]))?;
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hash[0..8],
        &hash[8..12],
        &hash[12..16],
        &hash[16..20],
        &hash[20..32]
    ))
}

/// Write times as a stored history holds them.
pub fn stamps(fields: &BTreeMap<String, Stamp>) -> Map<String, Value> {
    fields
        .iter()
        .map(|(unit, at)| (unit.clone(), json!([at.0, at.1, at.2])))
        .collect()
}

fn epoch() -> &'static str {
    "1970-01-01T00:00:00Z"
}

/// The civil time of a write, for a removal no row dated.
fn civil_time(at: &Stamp) -> String {
    chrono::DateTime::from_timestamp_millis(at.0)
        .map_or_else(|| epoch().to_owned(), |time| time.to_rfc3339())
}
