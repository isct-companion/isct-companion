//! A stored session record (`session_records`, slotledger `ftq4h5`) as the
//! person's layer reads it, and the content a write stores. The store keeps
//! each row's identity, revision and per-field write history beside it.
use super::*;
use serde_json::{Map, Value};

/// The course, id and record a stored row holds, or why this build cannot
/// read it. A field a later version added is left out of the difference
/// rather than refusing the row.
pub fn record_from_row(row: &Value) -> Checked<(String, String, Record)> {
    let unreadable = |why: &str| RuleError::InvalidInput(format!("session record: {why}"));
    let course = row
        .get("courseId")
        .and_then(Value::as_str)
        .filter(|course| !course.trim().is_empty())
        .ok_or_else(|| unreadable("it names no course"))?
        .to_owned();
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| unreadable("it has no id"))?
        .to_owned();
    let (target, delta) = record_parts(row)?;
    // The write history belongs to the revision that wrote it; an older
    // build that left it behind wrote the row as a whole (`edit_history`).
    let rev = row.get("rev").and_then(Value::as_u64);
    let history = row.get("history").filter(|history| {
        history
            .get("rev")
            .and_then(Value::as_u64)
            .is_none_or(|own| Some(own) == rev)
    });
    let written: BTreeMap<String, Stamp> = history
        .and_then(|history| history.get("fields"))
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(unit, at)| Some((unit.clone(), stamp(at)?)))
        .collect();
    let at = written.values().max().cloned().unwrap_or_else(|| {
        let ms = row
            .get("updatedAt")
            .and_then(Value::as_str)
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
            .map_or(0, |at| at.timestamp_millis());
        let rev = row.get("rev").and_then(Value::as_u64).unwrap_or_default();
        let device = row
            .get("updatedBy")
            .and_then(Value::as_str)
            .unwrap_or_default();
        Stamp(ms, rev, device.into())
    });
    Ok((
        course,
        id,
        Record {
            target,
            delta,
            at,
            written,
            placed: placed(row),
        },
    ))
}

/// The lessons the conversion of the old format placed a stored row on.
fn placed(row: &Value) -> BTreeSet<Target> {
    let listed = row.get("placed").and_then(Value::as_array);
    listed
        .into_iter()
        .flatten()
        .filter_map(|lesson| serde_json::from_str(lesson.as_str()?).ok())
        .collect()
}

/// The lesson a stored row changes and its difference: the target's slot
/// readable, every value in its type, the times in order, and an added lesson
/// only on a target the person added.
fn record_parts(row: &Value) -> Checked<(Target, Delta)> {
    let unreadable = |why: String| RuleError::InvalidInput(format!("session record: {why}"));
    let target: Target = row
        .get("target")
        .cloned()
        .ok_or_else(|| unreadable("it names no lesson".into()))
        .and_then(|target| {
            serde_json::from_value(target).map_err(|error| unreadable(error.to_string()))
        })?;
    target.slot.validate()?;
    let mut fields = Map::new();
    for unit in Delta::units() {
        if let Some(value) = row.get(unit) {
            fields.insert(unit.into(), value.clone());
        }
    }
    let delta: Delta = serde_json::from_value(Value::Object(fields))
        .map_err(|error| unreadable(error.to_string()))?;
    if let Some(when) = &delta.when {
        when.base.validate()?;
        when.mine.validate()?;
    }
    let exams = delta.exam.iter().flat_map(|d| [&d.base, &d.mine]);
    for exam in exams.flatten() {
        if let Some(time) = exam.time {
            let date = exam.date.unwrap_or(target.slot.date);
            Slot { date, time }.validate()?;
        }
    }
    let wrong_presence = match (&delta.presence, target.added) {
        (Some(d), false) => !d.base && d.mine,
        (Some(d), true) => d.base && !d.mine,
        (None, _) => false,
    };
    if wrong_presence {
        return Err(unreadable("its presence does not fit its lesson".into()));
    }
    Ok((target, delta))
}

/// Refuses a record a write would store that the person's layer could not
/// read (slotledger `ftq4h5`).
pub fn check_record(row: &Value) -> Checked<()> {
    record_parts(row).map(|_| ())
}

/// The person's layer of every course the stored rows name.
pub fn layers<'a>(rows: impl IntoIterator<Item = &'a Value>) -> BTreeMap<String, UserEdits> {
    let mut by_course = BTreeMap::<String, BTreeMap<String, Record>>::new();
    for row in rows {
        // A row this build cannot read is left out; `schedule_problems`
        // names it.
        if let Ok((course, id, record)) = record_from_row(row) {
            by_course.entry(course).or_default().insert(id, record);
        }
    }
    by_course
        .into_iter()
        .map(|(course, records)| {
            let user = UserEdits::from_records(&course, records);
            (course, user)
        })
        .collect()
}

/// What a record stores: its course, the lesson it changes and its
/// difference. The store gives it its id, revision and history.
pub fn record_content(course: &str, record: &Record) -> Checked<Value> {
    let mut row = serde_json::to_value(&record.delta)?;
    row["courseId"] = course.into();
    row["target"] = serde_json::to_value(record.target)?;
    if !record.placed.is_empty() {
        let placed: Checked<Vec<String>> = record
            .placed
            .iter()
            .map(|lesson| Ok(serde_json::to_string(lesson)?))
            .collect();
        row["placed"] = serde_json::to_value(placed?)?;
    }
    Ok(row)
}

/// A record as a stored row would hold it, write times included, for a
/// workspace that previews a write without storing it.
pub fn record_row(course: &str, id: &str, record: &Record) -> Checked<Value> {
    let mut row = record_content(course, record)?;
    row["id"] = id.into();
    let stamp = |at: &Stamp| serde_json::json!([at.0, at.1, at.2]);
    let fields: Map<String, Value> = record
        .written
        .iter()
        .map(|(unit, at)| (unit.clone(), stamp(at)))
        .collect();
    row["history"] = serde_json::json!({ "fields": fields });
    row["rev"] = record.at.1.max(1).into();
    Ok(row)
}

fn stamp(value: &Value) -> Option<Stamp> {
    let parts = value.as_array()?;
    Some(Stamp(
        parts.first()?.as_i64()?,
        parts.get(1)?.as_u64()?,
        parts.get(2)?.as_str()?.into(),
    ))
}
