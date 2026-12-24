//! A stored session record (`session_records`, slotledger `ftq4h5`) as the
//! person's layer reads it, and the content a write stores. The store keeps
//! each row's identity, revision and per-field write history beside it.
use super::*;
use serde_json::{Map, Value};

/// The course, id and record a stored row holds. None for a row this build
/// cannot read; a field a later version added is left out of the difference
/// rather than refusing the row.
pub fn record_from_row(row: &Value) -> Option<(String, String, Record)> {
    let course = row.get("courseId")?.as_str()?.to_owned();
    let id = row.get("id")?.as_str()?.to_owned();
    let target: Target = serde_json::from_value(row.get("target")?.clone()).ok()?;
    target.slot.validate().ok()?;
    let mut fields = Map::new();
    for unit in Delta::units() {
        if let Some(value) = row.get(unit) {
            fields.insert(unit.into(), value.clone());
        }
    }
    let delta: Delta = serde_json::from_value(Value::Object(fields)).ok()?;
    if let Some(when) = &delta.when {
        when.base.validate().ok()?;
        when.mine.validate().ok()?;
    }
    let written: BTreeMap<String, Stamp> = row
        .pointer("/history/fields")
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
    Some((
        course,
        id,
        Record {
            target,
            delta,
            at,
            written,
        },
    ))
}

/// The person's layer of every course the stored rows name.
pub fn layers<'a>(rows: impl IntoIterator<Item = &'a Value>) -> BTreeMap<String, UserEdits> {
    let mut by_course = BTreeMap::<String, BTreeMap<String, Record>>::new();
    for row in rows {
        if let Some((course, id, record)) = record_from_row(row) {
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
