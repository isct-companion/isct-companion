//! What the conversion of the old session format writes (slotledger
//! `7crxyp`): the record each old input makes, with the id that input gives
//! it and the times the person wrote and cleared it, and a removed record for
//! an old input the person took back before converting. Every device and copy
//! converting the same old rows writes the same records.
//!
//! Converting is no edit of the person's, and nothing it writes outranks one:
//! a record's fields keep the person's own times, and the old rows and dates
//! it retires are cleared at the time just after their own
//! (`conversion_time`), which any later edit, on any device, outranks. That
//! time also tells a removal the conversion made from one the person made.
use super::legacy::{old_field, Converted, Origin};
use crate::error::RuleError;
use crate::schedule::session_diff::{record_content, Delta, Record, Stamp};
use crate::workspace::contracts::ScheduleChange;
use crate::workspace::fields::CONVERSION_MARK;
use crate::workspace::records::not_deleted;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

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
/// write history, so a converted change keeps when the person made it; and
/// when each course's meetings were last written. A row missing here is read
/// from the workspace, without write history.
#[derive(Debug, Default)]
pub struct LegacyRows {
    pub schedule_overrides: Vec<StoredRow>,
    pub course_overrides: Vec<StoredRow>,
    pub meetings: BTreeMap<String, Stamp>,
    /// The session records as stored, removed ones included.
    pub session_records: Vec<StoredRow>,
}

/// A session record the store holds, as the conversion reads it.
#[derive(Clone, Debug)]
enum Known {
    /// Live: when the person last edited it, and when the lesson it names
    /// was last written, by the conversion (worked out) or by the person
    /// (chosen).
    Live {
        edited: Stamp,
        placed: Option<Stamp>,
        fields: BTreeMap<String, Stamp>,
    },
    /// Removed, at the time the store kept, if any.
    Removed(Option<Stamp>),
}

/// What becomes of an old change that goes with its date (`Outcome::Withdrawn`).
pub(super) enum Withdrawal {
    /// A removed record of the change.
    Remove(Value),
    /// The change is done with: nothing to write.
    Retire,
    /// Nothing tells what became of its date: it stays as it is.
    Keep,
}

/// The time the conversion writes at, from `after`: just after it, so any
/// later edit outranks it, marked as no one's edit (`fields::by_conversion`),
/// so a removal of the person's is told apart from the conversion's and
/// nothing the conversion writes brings a removed record back.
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
    /// The session records the store holds, by id.
    known: BTreeMap<String, Known>,
}

impl<'a> Stored<'a> {
    pub(super) fn new(workspace: &'a Value, stored: &'a LegacyRows) -> Self {
        let view = workspace["sessionRecords"].as_array().into_iter().flatten();
        let empty = StoredHistory::default();
        let rows: Vec<(&Value, &StoredHistory)> = if stored.session_records.is_empty() {
            view.map(|row| (row, &empty)).collect()
        } else {
            let rows = stored.session_records.iter();
            rows.map(|(row, history)| (row, history)).collect()
        };
        let known = rows
            .into_iter()
            .filter_map(|(row, history)| {
                let id = row["id"].as_str()?.to_owned();
                if !not_deleted(row) {
                    return Some((id, Known::Removed(history.deleted.clone())));
                }
                // What the conversion wrote is no edit of the person's.
                let edits = history.fields.values().filter(|at| !by_conversion(at));
                let edited = edits.max().cloned().unwrap_or_default();
                let placed = history.fields.get("target").cloned();
                let fields = history.fields.clone();
                let live = Known::Live {
                    edited,
                    placed,
                    fields,
                };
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
    /// One the conversion retired counts too: it is read again to place its
    /// change over newer meetings (`replaced`).
    fn change(&self, key: &str) -> Option<(&Value, Option<&StoredHistory>)> {
        let live = |row: &Value| row["targetKey"].as_str() == Some(key) && not_deleted(row);
        let view = self.workspace["scheduleOverrides"].as_array();
        let stored = self.stored.schedule_overrides.iter();
        let retired = |(row, history): &&StoredRow| {
            row["targetKey"].as_str() == Some(key)
                && history.deleted.as_ref().is_some_and(by_conversion)
        };
        stored
            .clone()
            .find(|(row, _)| live(row))
            .or_else(|| stored.clone().find(retired))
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
    /// cleared it, so another device's older copy of the value stays cleared.
    /// The lesson it names is no edit of the person's but where the course's
    /// meetings place the old input: it is written at the conversion's time
    /// after the meetings' own, apart from every field, so two devices placing
    /// one old change over different meetings agree on the newer meetings'
    /// lesson, an edit of a field never moves it, a lesson the person chooses
    /// later outranks it, and it never brings a removed record back.
    pub(super) fn record(&self, course: &str, one: &Converted) -> Result<Value, RuleError> {
        let record = Record {
            target: one.target,
            delta: one.delta.clone(),
            at: Stamp::default(),
            written: BTreeMap::new(),
        };
        let mut row = record_content(course, &record)?;
        let mut fields = BTreeMap::<String, Stamp>::new();
        let found = self.row(&one.origin);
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
        }
        let meetings = self.stored.meetings.get(course).cloned();
        let placed = conversion_time(&meetings.unwrap_or_default());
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

    /// What becomes of the old change `key`, which goes with the date `date`
    /// of `course`. Where the conversion made a lesson of the date and the
    /// person removed it since, the change is removed when that lesson was;
    /// where the person took the date out before converting, when they took
    /// it out. Where neither is told for sure, it stays as it is.
    pub(super) fn withdrawal(
        &self,
        key: &str,
        course: &str,
        date: &str,
    ) -> Result<Withdrawal, RuleError> {
        let Some((row, history)) = self.overlay(course) else {
            return Ok(Withdrawal::Keep);
        };
        let id = row["id"].as_str().unwrap_or(course);
        let source = self.identity(&Origin::Change { key: key.into() });
        let removed_at = match self.known.get(&record_id(&added(id, date))?) {
            Some(Known::Removed(Some(at))) => Some(at.clone()),
            Some(_) => None,
            None => {
                let listed = row["extraClasses"].as_array().into_iter().flatten();
                let still = listed.clone().any(|item| item.as_str() == Some(date));
                let unit = format!("extraClasses/{date}");
                let taken_out = history.fields.get(&unit).filter(|at| !by_conversion(at));
                taken_out.filter(|_| !still).cloned()
            }
        };
        let Some(at) = removed_at else {
            return Ok(Withdrawal::Keep);
        };
        Ok(match self.removal(&source, course, &at, None)? {
            Some(row) => Withdrawal::Remove(row),
            None => Withdrawal::Retire,
        })
    }

    /// The old session rows and added dates the conversion retired that it
    /// must read again, as converting the merged copy would: those whose
    /// lesson it worked out over meetings the course has changed since, the
    /// record still theirs (live, its lesson never chosen by the person); and
    /// rows that carry an edit their record has not taken, another device's
    /// edit of another field made before the conversion's own last one.
    /// Converting these again writes nothing else.
    pub(super) fn replaced(&self) -> (Vec<Value>, BTreeMap<String, Vec<String>>) {
        let behind = |source: &str, history: &StoredHistory| {
            let Ok(id) = record_id(source) else {
                return false;
            };
            let Some(Known::Live { fields, .. }) = self.known.get(&id) else {
                return false;
            };
            Delta::units().any(|unit| {
                let edit = old_field(unit).and_then(|field| history.fields.get(field));
                edit.is_some_and(|at| {
                    !by_conversion(at) && fields.get(unit).is_none_or(|taken| taken < at)
                })
            })
        };
        let stale = |source: &str, course: &str| {
            let Some(meetings) = self.stored.meetings.get(course) else {
                return false;
            };
            let Ok(id) = record_id(source) else {
                return false;
            };
            match self.known.get(&id) {
                Some(Known::Live {
                    placed: Some(placed),
                    ..
                }) => by_conversion(placed) && *placed < conversion_time(meetings),
                _ => false,
            }
        };
        let mut rows = Vec::new();
        for (row, history) in &self.stored.schedule_overrides {
            let retired = history.deleted.as_ref().is_some_and(by_conversion);
            let key = row["targetKey"].as_str().unwrap_or_default();
            let (Some(id), Some(course)) = (row["id"].as_str(), self.course_of(key)) else {
                continue;
            };
            if retired && (stale(&changed(id), &course) || behind(&changed(id), history)) {
                let mut live = row.clone();
                if let Some(object) = live.as_object_mut() {
                    object.remove("deletedAt");
                }
                rows.push(live);
            }
        }
        let mut dates = BTreeMap::<String, Vec<String>>::new();
        for (row, history) in &self.stored.course_overrides {
            let (Some(id), Some(course)) = (row["id"].as_str(), row["courseId"].as_str()) else {
                continue;
            };
            for (unit, at) in &history.fields {
                let Some(date) = unit.strip_prefix("extraClasses/") else {
                    continue;
                };
                if by_conversion(at) && stale(&added(id, date), course) {
                    dates
                        .entry(course.to_owned())
                        .or_default()
                        .push(date.to_owned());
                }
            }
        }
        (rows, dates)
    }

    /// A removed record for each old input the person took back before
    /// converting: a session row they deleted, and a class date they took
    /// out of a course's `extraClasses`. Another device converting its copy
    /// of the input makes a record of the same id, which the removal
    /// outranks where it is the later. A removal the conversion made is no
    /// one's (`conversion_time`).
    pub(super) fn withdrawn(&self) -> Result<Vec<Value>, RuleError> {
        let mut removed = Vec::new();
        for (row, history) in &self.stored.schedule_overrides {
            let (Some(at), Some(id)) = (&history.deleted, row["id"].as_str()) else {
                continue;
            };
            let names_session = serde_json::from_value::<ScheduleChange>(row.clone())
                .is_ok_and(|change| change.names_session());
            if by_conversion(at) || !names_session {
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
                let still = listed
                    .into_iter()
                    .flatten()
                    .any(|item| item.as_str() == Some(date));
                if still || by_conversion(at) {
                    continue;
                }
                removed.extend(self.removal(&added(id, date), course, at, None)?);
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
            Some(Known::Removed(_)) => return Ok(None),
            Some(Known::Live { edited, .. }) if edited >= at => return Ok(None),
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

/// What names a date a course's `extraClasses` added, its overlay row `row`'s.
pub(super) fn added(row: &str, date: &str) -> String {
    format!("course_overrides/{row}/{date}")
}

/// The id of the record the old input `source` makes, on every device and
/// over any timetable: from that input alone.
pub(super) fn record_id(source: &str) -> Result<String, RuleError> {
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
