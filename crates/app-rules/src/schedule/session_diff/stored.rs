//! A stored session record (`session_records`, slotledger `ftq4h5`) as the
//! person's layer reads it, and the record a write stores. The store keeps
//! each row's identity, revision and per-field write history beside it.
use super::*;
use crate::workspace::contracts::{SessionRecord, SyncMeta};
use crate::workspace::fields::FieldTimes;

/// The course, id and difference a stored record holds, or why this build
/// cannot read it. A field a later version added is left out of the difference
/// rather than refusing the record.
pub fn record_from_row(row: &SessionRecord) -> Checked<(String, String, Record)> {
    if row.course_id.trim().is_empty() {
        return Err(unreadable("it names no course"));
    }
    let (target, delta) = record_parts(row)?;
    let written = row.history.as_ref();
    let written = written.map_or_else(BTreeMap::new, |history| history.fields.clone());
    let at = written.values().max().cloned();
    let record = Record {
        target,
        delta,
        at: at.unwrap_or_else(|| stamp_of(&row.meta)),
        written,
        placed: placed(row),
    };
    Ok((row.course_id.clone(), row.meta.id.clone(), record))
}

fn unreadable(why: impl std::fmt::Display) -> RuleError {
    RuleError::InvalidInput(format!("session record: {why}"))
}

/// When a record without a write history was last written.
fn stamp_of(meta: &SyncMeta) -> Stamp {
    let ms = chrono::DateTime::parse_from_rfc3339(&meta.updated_at)
        .map_or(0, |at| at.timestamp_millis());
    Stamp(ms, meta.rev, meta.updated_by.clone())
}

/// The lessons the conversion of the old format placed a stored record on.
fn placed(row: &SessionRecord) -> BTreeSet<Target> {
    let listed = row.placed.iter().flatten();
    listed
        .filter_map(|lesson| serde_json::from_str(lesson).ok())
        .collect()
}

/// The lesson a stored record changes and its difference: the target's slot
/// readable, every value in its type, the times in order, and an added lesson
/// only on a target the person added.
fn record_parts(row: &SessionRecord) -> Checked<(Target, Delta)> {
    let target = Target::deserialize(&row.target).map_err(unreadable)?;
    target.slot.validate()?;
    let delta = serde_json::to_value(&row.change)?;
    let delta = Delta::deserialize(delta).map_err(unreadable)?;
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
        return Err(unreadable("its presence does not fit its lesson"));
    }
    Ok((target, delta))
}

/// Refuses a record a write would store that the person's layer could not
/// read (slotledger `ftq4h5`).
pub fn check_record(row: &SessionRecord) -> Checked<()> {
    record_parts(row).map(|_| ())
}

/// The person's layer of every course the stored records name.
pub fn layers<'a>(
    rows: impl IntoIterator<Item = &'a SessionRecord>,
) -> BTreeMap<String, UserEdits> {
    let mut by_course = BTreeMap::<String, BTreeMap<String, Record>>::new();
    for row in rows {
        // A record this build cannot read is left out; `schedule_problems`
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
pub fn record_content(course: &str, record: &Record) -> Checked<SessionRecord> {
    let delta = serde_json::to_value(&record.delta)?;
    let placed = record.placed.iter().map(serde_json::to_string);
    let placed = placed.collect::<Result<Vec<_>, _>>()?;
    Ok(SessionRecord {
        meta: SyncMeta::default(),
        course_id: course.to_owned(),
        target: serde_json::to_value(record.target)?,
        change: serde_json::from_value(delta)?,
        placed: (!placed.is_empty()).then_some(placed),
        history: None,
    })
}

/// A session record with its id, revision and field clocks. The migration
/// adds sync metadata to the same record previews use.
pub fn record_row(course: &str, id: &str, record: &Record) -> Checked<SessionRecord> {
    let mut row = record_content(course, record)?;
    row.meta.id = id.to_owned();
    row.meta.rev = record.at.1.max(1);
    row.history = Some(FieldTimes { fields: record.written.clone() });
    Ok(row)
}
