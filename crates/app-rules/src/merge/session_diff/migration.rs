//! One-shot conversion of a course's schedule overrides, including clears.
//! Supply reconciled legacy rows and only evidence from their original
//! revision. Nothing in this module reads the current array of meetings.
use super::*;
use crate::merge::edit_history;
use crate::workspace::{
    contracts::{ScheduleOverride, SessionExam},
    dates::parse_civil_date,
};
use serde_json::Value;

/// A verified historical observation, or a mapping explicitly confirmed by
/// the user. Match the entire input row: concurrent writers can share a rev.
#[derive(Clone, Debug)]
pub struct Origin {
    course: String,
    record: Value,
    lesson: Lesson,
    before: Option<Slot>,
    after: Option<Slot>,
}

impl Origin {
    /// The caller must prove that this is the edit-time publication, or
    /// obtain the person's confirmation. Today's position is not evidence.
    pub fn verified(record: &Value, original: &Base, slot: Slot) -> Checked<Self> {
        if original.availability != Availability::Complete {
            return Err(RuleError::conflict(
                "An incomplete source cannot establish an origin",
            ));
        }
        let lesson = original
            .get(slot)
            .ok_or_else(|| RuleError::conflict("Unresolved original lesson"))?;
        let neighbours = original.neighbours(slot)?;
        Ok(Self {
            course: original.course.clone(),
            record: record.clone(),
            lesson: lesson.clone(),
            before: neighbours.before,
            after: neighbours.after,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    MissingOrigin,
    AmbiguousOrigin,
    DuplicateTarget,
    Unsupported,
    Invalid,
}

/// Kept outside the live rows. This also preserves unknown fields and
/// tombstones on a rejected input, so the staging step is lossless.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub reason: Reason,
    pub record: Value,
}

#[derive(Debug)]
pub struct Converted {
    pub replica: Replica,
    pub pending: Vec<Pending>,
    /// Corrections to independent timetable exams stay with that owner.
    pub exams: Vec<Value>,
    pub converted: usize,
}

impl Converted {
    /// Compare all three destinations after the store has read the candidate
    /// generation back. Equal row counts alone cannot detect a swapped edit.
    pub fn verify_staged(&self, live: &[u8], pending: &[Pending], exams: &[Value]) -> Checked<()> {
        let restored = Replica::decode(live)?;
        if restored.course != self.replica.course
            || restored.rows != self.replica.rows
            || restored.rows.len() != self.converted
            || pending != self.pending
            || exams != self.exams
        {
            return Err(RuleError::corrupt(
                "Session conversion read-back differs from the candidate",
            ));
        }
        Ok(())
    }
}

const KEYS: &[&str] = &[
    "id",
    "rev",
    "updatedAt",
    "updatedBy",
    "deletedAt",
    "history",
    "targetKey",
    "targetKind",
    "courseId",
    "hidden",
    "date",
    "periods",
    "startTime",
    "endTime",
    "room",
    "title",
    "mark",
    "exam",
    "base",
];
const UNITS: &[(&str, &str)] = &[
    ("hidden", "presence"),
    ("when", "when"),
    ("mark", "mark"),
    ("room", "room"),
    ("title", "title"),
    ("exam", "exam"),
    ("targetKey", "nearby"),
];

fn time(start: &Option<String>, end: &Option<String>) -> Checked<Option<Time>> {
    let parse = |s: &str| {
        NaiveTime::parse_from_str(s, "%H:%M").map_err(|_| RuleError::corrupt("Bad legacy time"))
    };
    match (start, end) {
        (Some(a), Some(b)) => Ok(Some(Time::Clock {
            start: parse(a)?,
            end: parse(b)?,
        })),
        (None, None) => Ok(None),
        _ => Err(RuleError::corrupt("Incomplete range requires review")),
    }
}

fn exam(value: &SessionExam) -> Checked<Exam> {
    Ok(Exam {
        date: value.date.as_deref().map(parse_civil_date).transpose()?,
        time: time(&value.start_time, &value.end_time)?,
        room: value.room.clone(),
    })
}

fn set<T>(value: Option<T>) -> Edit<T> {
    value.map_or(Edit::Leave, Edit::Set)
}

fn convert_row(course: &str, old: &ScheduleOverride, origin: &Origin) -> Checked<Value> {
    let change = &old.change;
    change.validate()?;
    let base = &origin.lesson;
    base.validate()?;
    let at = base.when;
    if old.meta.id.trim().is_empty()
        || old
            .meta
            .deleted_at
            .as_deref()
            .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_err())
    {
        return Err(RuleError::corrupt("Invalid identity or deletion time"));
    }
    if !change.target_key.ends_with(&format!("-{}", at.date))
        || change.course_id.as_deref().is_some_and(|id| id != course)
        || change
            .target_key
            .rsplit_once("-weekly-")
            .is_some_and(|(owner, _)| owner != course)
        || change
            .target_key
            .rsplit_once("-extra-")
            .is_some_and(|(owner, _)| owner != course)
    {
        return Err(RuleError::corrupt(
            "Legacy reference does not match the original",
        ));
    }
    let mut row = if old.meta.deleted_at.is_some() {
        serde_json::json!({})
    } else {
        let date = change
            .date
            .as_deref()
            .map(parse_civil_date)
            .transpose()?
            .unwrap_or(at.date);
        let clock = time(&change.start_time, &change.end_time)?
            .or_else(|| change.periods.map(|(a, b)| Time::Periods([a, b])))
            .unwrap_or(at.time);
        let draft = Draft {
            when: Edit::Set(Slot { date, time: clock }),
            mark: set(change
                .mark
                .as_ref()
                .map(|s| serde_json::from_value(Value::String(s.clone())))
                .transpose()?),
            title: set(change.title.clone().map(Some)),
            room: set(change.room.clone().map(Some)),
            exam: set(change.exam.as_ref().map(exam).transpose()?.map(Some)),
        };
        let user = UserEdits::empty(course);
        let form = Form::historical(course, base.clone(), origin.before, origin.after);
        let mut result = user.change(&form, draft)?;
        if change.hidden {
            result = result.hide(&form.with_edits(&result))?;
        }
        serde_json::to_value(result.changes.remove(&at).unwrap_or_default())?
    };
    edit_history::project_units("schedule_overrides", &origin.record, &mut row, UNITS);
    replica::read(&row)?;
    Ok(row)
}

enum Route {
    Exam,
    Converted(Slot, Value),
}

fn route(course: &str, record: &Value, origins: &[Origin]) -> Result<Route, Reason> {
    let old: ScheduleOverride =
        serde_json::from_value(record.clone()).map_err(|_| Reason::Invalid)?;
    let change = &old.change;
    if change.names_exam() {
        return Ok(Route::Exam);
    }
    if !change.names_session()
        || change.base.is_some()
        || record
            .as_object()
            .is_none_or(|o| o.keys().any(|name| !KEYS.contains(&name.as_str())))
        || record["exam"].as_object().is_some_and(|o| {
            o.keys()
                .any(|name| !["date", "startTime", "endTime", "room"].contains(&name.as_str()))
        })
    {
        return Err(Reason::Unsupported);
    }
    let mut matches = origins
        .iter()
        .filter(|o| o.course == course && o.record == *record);
    let origin = matches.next().ok_or(Reason::MissingOrigin)?;
    if matches.next().is_some() {
        return Err(Reason::AmbiguousOrigin);
    }
    let row = convert_row(course, &old, origin).map_err(|_| Reason::Invalid)?;
    Ok(Route::Converted(origin.lesson.when, row))
}

/// Pure staging. Every legacy input must have exactly one destination before
/// a caller may publish. Quarantine every colliding record, regardless of order.
pub fn convert(course: &str, records: &[Value], origins: &[Origin]) -> Checked<Converted> {
    let mut result = Converted {
        replica: Replica::empty(course)?,
        pending: vec![],
        exams: vec![],
        converted: 0,
    };
    let mut by_slot = BTreeMap::<Slot, Vec<(&Value, Value)>>::new();
    for record in records {
        match route(course, record, origins) {
            Ok(Route::Exam) => result.exams.push(record.clone()),
            Ok(Route::Converted(slot, row)) => by_slot.entry(slot).or_default().push((record, row)),
            Err(reason) => result.pending.push(Pending {
                reason,
                record: record.clone(),
            }),
        }
    }
    for (slot, group) in by_slot {
        if group.len() == 1 {
            for (_, row) in group {
                result.replica.rows.insert(slot, row);
            }
        } else {
            result
                .pending
                .extend(group.into_iter().map(|(old, _)| Pending {
                    reason: Reason::DuplicateTarget,
                    record: old.clone(),
                }));
        }
    }
    result.converted = result.replica.rows.len();
    if result.converted + result.pending.len() + result.exams.len() != records.len() {
        return Err(RuleError::corrupt("Incomplete session conversion"));
    }
    result.verify_staged(&result.replica.encode()?, &result.pending, &result.exams)?;
    Ok(result)
}
