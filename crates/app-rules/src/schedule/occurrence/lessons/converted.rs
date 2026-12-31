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
//! the old input's own (`Stamp::conversion_time`), marked as no one's edit.
use super::legacy::{names_course, Converted, Origin};
use crate::error::RuleError;
use crate::schedule::exams::own_row;
use crate::schedule::session_diff::{record_from_row, record_row, Delta, Record, Stamp};
use crate::workspace::contracts::{ScheduleChange, SessionRecord, Workspace};
use crate::workspace::fields::{Written, LEGACY_ID};
use crate::workspace::records::{array, not_deleted, text};
use crate::workspace::rows::Stored as _;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// The stored rows of the old format, deleted ones included, with their
/// write history. A row missing here is read from the workspace, without
/// write history.
#[derive(Debug, Default)]
pub struct LegacyRows {
    pub schedule_overrides: Vec<(Value, Written)>,
    pub course_overrides: Vec<(Value, Written)>,
}

/// The old rows a conversion reads its records' ids and write times from.
pub(super) struct Stored<'a> {
    workspace: &'a Workspace,
    stored: &'a LegacyRows,
    // Only a removal needs to inspect the newer edits of its exact record.
    known: BTreeMap<&'a str, &'a SessionRecord>,
}

impl<'a> Stored<'a> {
    pub(super) fn new(workspace: &'a Workspace, stored: &'a LegacyRows) -> Self {
        let known = workspace.session_records.iter();
        let known = known.map(|row| (row.meta.id.as_str(), row)).collect();
        Self { workspace, stored, known }
    }

    /// The live old row of the session change `key`, and its write history.
    fn change(&self, key: &str) -> Option<(Cow<'_, Value>, Option<&Written>)> {
        let live = |row: &Value| row["targetKey"].as_str() == Some(key) && not_deleted(row);
        let stored = self.stored.schedule_overrides.iter();
        let stored = stored.map(|(row, history)| (row, Some(history)));
        if let Some((row, history)) = stored.into_iter().find(|(row, _)| live(row)) {
            return Some((Cow::Borrowed(row), history));
        }
        let shown = own_row(self.workspace, key)?;
        Some((Cow::Owned(serde_json::to_value(shown).ok()?), None))
    }

    /// The course's own overlay row, which lists its added dates.
    fn overlay(&self, course: &str) -> Option<&(Value, Written)> {
        self.stored
            .course_overrides
            .iter()
            .find(|(row, _)| row["courseId"].as_str() == Some(course) && not_deleted(row))
    }

    /// Read each old input once. Its id does not depend on which lesson a
    /// device found, and a device without the physical row uses the old key.
    pub(super) fn record(&self, course: &str, one: Converted) -> Result<Value, RuleError> {
        let found = match &one.origin {
            Origin::Change { key } => self.change(key),
            Origin::Added { .. } => self
                .overlay(course)
                .map(|(row, history)| (Cow::Borrowed(row), Some(history))),
        };
        let old = found.as_ref().map(|(row, _)| &**row);
        let id = old.and_then(old_id);
        let source = match &one.origin {
            Origin::Change { key } => changed(id.unwrap_or(key)),
            Origin::Added { date } => added(id.unwrap_or(course), date),
        };
        let history = found.as_ref().and_then(|(_, history)| *history);
        let written = one.write_times(history.unwrap_or(&Written::default()))?;
        let record = Record {
            target: one.target,
            delta: one.delta,
            at: Stamp::default(),
            written,
            placed: BTreeSet::from([one.target]),
        };
        let mut row = serde_json::to_value(record_row(course, &record_id(&source)?, &record)?)?;
        let (updated_at, updated_by) = old
            .filter(|row| row["updatedAt"].is_string())
            .map(|row| (row["updatedAt"].clone(), row["updatedBy"].clone()))
            .unwrap_or_else(|| (epoch().into(), "".into()));
        row["updatedAt"] = updated_at;
        row["updatedBy"] = updated_by;
        row["source"] = json!({"provider": "manual"});
        row["history"]["rev"] = row["rev"].clone();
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
            .is_some_and(Stamp::by_conversion)
        {
            return Ok(None);
        }
        record_id(&added(old_id(row).unwrap_or(course), date)).map(Some)
    }

    /// A removed record for each old input the person took back before
    /// converting: a session row they deleted, and a class date they took
    /// out of a course's `extraClasses`. Another device converting its copy
    /// of the input makes a record of the same id, which the removal
    /// outranks where it is the later. A removal the conversion made is no
    /// one's (`Stamp::conversion_time`).
    pub(super) fn withdrawn(&self, retire: &mut BTreeSet<String>) -> Result<Vec<Value>, RuleError> {
        let mut removed = Vec::new();
        let mut dates = BTreeMap::new();
        for (row, history) in &self.stored.course_overrides {
            let (Some(id), Some(course)) = (old_id(row), row["courseId"].as_str()) else {
                continue;
            };
            let listed = array(row, "extraClasses");
            for (unit, at) in &history.fields {
                let Some(date) = unit.strip_prefix("extraClasses/") else {
                    continue;
                };
                let still = listed.iter().any(|item| item.as_str() == Some(date));
                if still || at.by_conversion() {
                    continue;
                }
                dates.insert(format!("{course}-extra-{date}"), (course, at));
                removed.extend(self.removal(&added(id, date), course, at, None)?);
            }
        }
        // A date takes its dependent change with it, even if the conversion
        // already retired the old row. The row still gives us the exact id.
        for (row, history) in &self.stored.schedule_overrides {
            let (Some(id), Some(key)) = (old_id(row), row["targetKey"].as_str()) else {
                continue;
            };
            let date = dates.get(key).copied();
            let deleted = history.deleted.as_ref().filter(|at| !at.by_conversion());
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
        if let Some(row) = self.known.get(id.as_str()) {
            if row.is_deleted() {
                return Ok(None);
            }
            let Ok((_, _, record)) = record_from_row(row) else {
                return Ok(None);
            };
            let edited = record
                .written
                .into_values()
                .filter(|at| !at.by_conversion())
                .max()
                .unwrap_or_default();
            if edited >= *at {
                return Ok(None);
            }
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
                "deletion": {"at": at, "deleted": deleted},
            },
        })))
    }

    /// The course whose sessions an old change's key names.
    fn course_of(&self, key: &str) -> Option<String> {
        let courses = self.workspace.courses.iter();
        courses
            .map(|course| course.meta.id.as_str())
            .filter(|id| names_course(key, id))
            .max_by_key(|id| id.len())
            .map(str::to_owned)
    }
}

impl Converted {
    /// User fields keep their own clocks, even when cleared. An added date
    /// supplies one clock for the whole lesson. Only its inferred placement
    /// gets the conversion stamp, so a person's later choice always wins.
    fn write_times(&self, history: &Written) -> Result<BTreeMap<String, Stamp>, RuleError> {
        let mut fields = BTreeMap::new();
        let latest = history.fields.values().max();
        let fallback = match &self.origin {
            Origin::Change { .. } => latest,
            Origin::Added { date } => history
                .fields
                .get(&format!("extraClasses/{date}"))
                .or(latest),
        };
        for unit in Delta::units().filter(|unit| *unit != "nearby") {
            let direct = match self.origin {
                Origin::Change { .. } => {
                    old_field(unit).and_then(|field| history.fields.get(field))
                }
                Origin::Added { .. } => None,
            };
            // Only a field explicitly named by the old writer can be a clear.
            let at = direct.or(fallback.filter(|_| self.delta.has_unit(unit)));
            if let Some(at) = at {
                fields.insert(unit.to_owned(), at.clone());
            }
        }
        let placed = fields
            .values()
            .max()
            .or(latest)
            .unwrap_or(&Stamp::default())
            .conversion_time();
        let lesson = serde_json::to_string(&self.target)?;
        fields.insert(format!("placed/{lesson}"), placed.clone());
        fields.insert("courseId".into(), placed.clone());
        fields.insert("target".into(), placed.clone());
        if self.delta.nearby.is_some() {
            fields.insert("nearby".into(), placed);
        }
        Ok(fields)
    }
}

/// The id an old row was made with, which names its record on every device.
fn old_id(row: &Value) -> Option<&str> {
    text(row, LEGACY_ID).or_else(|| text(row, "id"))
}

fn old_field(unit: &str) -> Option<&str> {
    match unit {
        "presence" => Some("hidden"),
        "when" | "room" | "mark" | "title" | "exam" => Some(unit),
        _ => None,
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

fn epoch() -> &'static str {
    "1970-01-01T00:00:00Z"
}

/// The civil time of a write, for a removal no row dated.
fn civil_time(at: &Stamp) -> String {
    chrono::DateTime::from_timestamp_millis(at.0)
        .map_or_else(|| epoch().to_owned(), |time| time.to_rfc3339())
}
