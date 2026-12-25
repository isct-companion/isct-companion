//! What the conversion of the old session format writes (slotledger
//! `7crxyp`): each record with the id its old rows give it and the times the
//! person wrote and cleared them, and a removed record for an old change the
//! person took back before converting. Every device and copy converting the
//! same old rows writes the same records.
use super::legacy::{old_field, Origin};
use crate::error::RuleError;
use crate::schedule::session_diff::{record_content, Delta, Record, Stamp, Target};
use crate::workspace::contracts::ScheduleChange;
use crate::workspace::records::not_deleted;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The field an old session row the conversion retired carries, so its
/// removal is not taken for the person's.
pub const CONVERTED: &str = "converted";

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
/// write history, so a converted change keeps when the person made it. A row
/// missing here is read from the workspace, without write history.
#[derive(Debug, Default)]
pub struct LegacyRows {
    pub schedule_overrides: Vec<StoredRow>,
    pub course_overrides: Vec<StoredRow>,
}

/// The old rows a conversion reads its records' ids and write times from.
pub(super) struct Stored<'a> {
    workspace: &'a Value,
    stored: &'a LegacyRows,
    /// The ids of the session records the workspace holds, removed ones
    /// included.
    known: BTreeSet<&'a str>,
}

impl<'a> Stored<'a> {
    pub(super) fn new(workspace: &'a Value, stored: &'a LegacyRows) -> Self {
        let rows = workspace["sessionRecords"].as_array().into_iter().flatten();
        Self {
            workspace,
            stored,
            known: rows.filter_map(|row| row["id"].as_str()).collect(),
        }
    }

    /// The live old row of the session change `key`, and its write history.
    fn change(&self, key: &str) -> Option<(&Value, Option<&StoredHistory>)> {
        let live = |row: &Value| row["targetKey"].as_str() == Some(key) && not_deleted(row);
        let view = self.workspace["scheduleOverrides"].as_array();
        let stored = self.stored.schedule_overrides.iter();
        stored
            .clone()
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
            Origin::Change { key, .. } => {
                let row = self.change(key).map(|(row, _)| row);
                changed(&id(row).unwrap_or_else(|| key.clone()))
            }
            Origin::Added { course, date } => {
                let row = self.overlay(course).map(|(row, _)| row);
                added(&id(row).unwrap_or_else(|| course.clone()), date)
            }
        }
    }

    /// When the person wrote what `origin` gave a unit, and the old row: the
    /// field's own time in that row, or the row's latest write. None for a
    /// row whose write history this device does not hold.
    fn written(&self, origin: &Origin) -> Option<(Stamp, &Value)> {
        let (row, history, unit) = match origin {
            Origin::Change { key, field } => {
                let (row, history) = self.change(key)?;
                (row, history?, field.map(str::to_owned))
            }
            Origin::Added { course, date } => {
                let (row, history) = self.overlay(course)?;
                (row, history, Some(format!("extraClasses/{date}")))
            }
        };
        let latest = || history.fields.values().max().cloned();
        let at = unit
            .and_then(|unit| history.fields.get(&unit).cloned())
            .or_else(latest)?;
        Some((at, row))
    }

    /// The converted record of the person's change `delta` to `target`, its
    /// units from the old inputs `units` names. A unit the record holds keeps
    /// when the person wrote it; one an old change of it last cleared keeps
    /// when they cleared it, so another device's older copy of the value
    /// stays cleared.
    pub(super) fn record(
        &self,
        course: &str,
        target: Target,
        delta: Delta,
        units: &BTreeMap<&'static str, Origin>,
    ) -> Result<Value, RuleError> {
        let record = Record {
            target,
            delta,
            at: Stamp::default(),
            written: BTreeMap::new(),
        };
        let mut row = record_content(course, &record)?;
        let mut fields = BTreeMap::<String, Stamp>::new();
        let mut edited: Option<(Stamp, &Value)> = None;
        for unit in Delta::units().filter(|unit| record.delta.has_unit(unit)) {
            let Some((at, from)) = units.get(unit).and_then(|origin| self.written(origin)) else {
                continue;
            };
            if edited.as_ref().is_none_or(|(latest, _)| at > *latest) {
                edited = Some((at.clone(), from));
            }
            fields.insert(unit.into(), at);
        }
        let changes: BTreeSet<&str> = units
            .values()
            .filter_map(|origin| match origin {
                Origin::Change { key, .. } => Some(key.as_str()),
                Origin::Added { .. } => None,
            })
            .collect();
        for key in changes {
            let Some((_, Some(history))) = self.change(key) else {
                continue;
            };
            for unit in Delta::units().filter(|unit| !record.delta.has_unit(unit)) {
                let cleared = old_field(unit).and_then(|field| history.fields.get(field));
                if let Some(at) = cleared {
                    let held = fields.entry(unit.into()).or_insert_with(|| at.clone());
                    *held = held.clone().max(at.clone());
                }
            }
        }
        // The lesson the record names was the old change's from the start.
        if let Some((at, _)) = &edited {
            for unit in ["courseId", "target", "nearby"] {
                if row.get(unit).is_some() {
                    fields.entry(unit.into()).or_insert_with(|| at.clone());
                }
            }
        }
        let sources: BTreeSet<String> =
            units.values().map(|origin| self.identity(origin)).collect();
        row["id"] = record_id(&sources, course, Some(target))?.into();
        let (updated_at, updated_by) = edited
            .as_ref()
            .map(|(_, from)| (from["updatedAt"].clone(), from["updatedBy"].clone()))
            .unwrap_or_else(|| (epoch().into(), "".into()));
        row["updatedAt"] = updated_at;
        row["updatedBy"] = updated_by;
        row["rev"] = 1.into();
        row["source"] = json!({"provider": "manual"});
        row["history"] = json!({"rev": 1, "fields": stamps(&fields)});
        Ok(row)
    }

    /// A removed record for each old change the person took back before
    /// converting: a session row they deleted, and a class date they took
    /// out of a course's `extraClasses`. Another device converting its copy
    /// of the change makes a record of the same id, which the removal
    /// outranks where it is the later. None is made twice.
    pub(super) fn withdrawn(&self) -> Result<Vec<Value>, RuleError> {
        let mut removed = Vec::new();
        for (row, history) in &self.stored.schedule_overrides {
            let (Some(at), Some(id)) = (&history.deleted, row["id"].as_str()) else {
                continue;
            };
            let names_session = serde_json::from_value::<ScheduleChange>(row.clone())
                .is_ok_and(|change| change.names_session());
            if row.get(CONVERTED).is_some_and(|marked| marked == true) || !names_session {
                continue;
            }
            let key = row["targetKey"].as_str().unwrap_or_default();
            let course = row["courseId"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| self.course_of(key));
            if let Some(course) = course {
                let deleted = row["deletedAt"].as_str().map(str::to_owned);
                removed.extend(self.removal(&changed(id), &course, at, deleted)?);
            }
        }
        for (row, history) in &self.stored.course_overrides {
            let (Some(id), Some(course)) = (row["id"].as_str(), row["courseId"].as_str()) else {
                continue;
            };
            let listed = row["extraClasses"].as_array();
            for (unit, at) in &history.fields {
                let Some(date) = unit.strip_prefix("extraClasses/") else {
                    continue;
                };
                if listed
                    .into_iter()
                    .flatten()
                    .any(|item| item.as_str() == Some(date))
                {
                    continue;
                }
                removed.extend(self.removal(&added(id, date), course, at, None)?);
            }
        }
        Ok(removed)
    }

    /// The removed record of the old input `source`, removed at `at`; none
    /// where a record of that id is held already, the one this device
    /// converted from it included.
    fn removal(
        &self,
        source: &str,
        course: &str,
        at: &Stamp,
        deleted: Option<String>,
    ) -> Result<Option<Value>, RuleError> {
        let id = record_id(&BTreeSet::from([source.to_owned()]), course, None)?;
        if self.known.contains(id.as_str()) {
            return Ok(None);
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

/// The id of the record the old inputs `sources` make. A lesson the person
/// added is named by its added date, whatever old changes of it say; any
/// other by the old changes it holds. Neither depends on the timetable a
/// device reads them with. Only a record with no old input of its own is
/// named by its course and lesson.
fn record_id(
    sources: &BTreeSet<String>,
    course: &str,
    target: Option<Target>,
) -> Result<String, RuleError> {
    let dates: BTreeSet<&String> = sources
        .iter()
        .filter(|source| source.starts_with("course_overrides/"))
        .collect();
    let named = if !dates.is_empty() {
        json!(["session-record", dates])
    } else if !sources.is_empty() {
        json!(["session-record", sources])
    } else {
        json!(["session-record", course, target])
    };
    let hash = crate::workspace::versions::content_hash(&named)?;
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hash[0..8],
        &hash[8..12],
        &hash[12..16],
        &hash[16..20],
        &hash[20..32]
    ))
}

/// Write times as a record's stored history holds them.
fn stamps(fields: &BTreeMap<String, Stamp>) -> Map<String, Value> {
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
