//! The person's change to one class session, as `scheduleOverrides` stores it,
//! and what the session becomes with it.
use super::contracts::{Occurrence, OccurrenceKind};
use super::times::period_pair;
use crate::error::RuleError;
use crate::workspace::periods::{canonical_clock, clock_for_periods, TeachingPeriod};
use crate::workspace::records::text;
use serde_json::Value;

/// A stored change to a class session. Rows written without `targetKind`
/// name a session too; `exam` rows belong to the exam timetable.
pub(crate) fn names_session(row: &Value) -> bool {
    text(row, "targetKind").is_none_or(|kind| kind == "course")
}

/// The day a session's record puts it on: a marked exam's own date, else the
/// class's corrected one.
pub(crate) fn session_date(row: &Value) -> Option<&str> {
    let marked = matches!(text(row, "mark"), Some("exam" | "quiz"));
    marked
        .then(|| row.get("exam").and_then(|exam| text(exam, "date")))
        .flatten()
        .or_else(|| text(row, "date"))
}

/// The session with the person's `change`: hidden, or moved and re-roomed,
/// then marked, then given the marked exam's own date, time and room over the
/// class's. A correction that cannot be read leaves the session as it was;
/// `schedule_problems` reports the record.
pub(super) fn changed(
    mut block: Occurrence,
    change: &Value,
    teaching_periods: &[TeachingPeriod],
) -> Option<Occurrence> {
    if change.get("hidden").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if correct(&mut block, change, teaching_periods).is_ok() {
        mark(&mut block, change);
        let exam = change.get("exam").filter(|exam| exam.is_object());
        if let Some(exam) = exam.filter(|_| block.kind == OccurrenceKind::Exam) {
            // Left at the class's date, time and room when it cannot be read.
            correct(&mut block, exam, teaching_periods).ok();
        }
    }
    Some(block)
}

/// Puts the fields `row` gives on the block: all of them, or none when its
/// times cannot be read.
fn correct(
    block: &mut Occurrence,
    row: &Value,
    teaching_periods: &[TeachingPeriod],
) -> Result<(), RuleError> {
    let (start, end) = corrected_clock(row, teaching_periods)?;
    if let Some(date) = text(row, "date").filter(|date| *date != block.date) {
        block.date = date.into();
        // Moved to another day, it takes place there, whatever cancelled it
        // on its own day.
        block.cancelled = None;
    }
    if let Some(title) = text(row, "title") {
        block.title = title.into();
    }
    if let Some(room) = text(row, "room").filter(|room| *room != block.room) {
        block.room = room.into();
        block.room_label = room.into();
        block.room_place = None;
    }
    if let Some(course_id) = text(row, "courseId") {
        block.course_id = Some(course_id.into());
    }
    if let Some(start) = start {
        block.start_time = start;
    }
    if let Some(end) = end {
        block.end_time = end;
    }
    block.overridden = Some(true);
    Ok(())
}

/// The start and the end a correction gives, its own times before those of
/// its periods.
fn corrected_clock(
    row: &Value,
    teaching_periods: &[TeachingPeriod],
) -> Result<(Option<String>, Option<String>), RuleError> {
    let (start, end) = match period_pair(row)? {
        Some(periods) => {
            let (start, end) = clock_for_periods(teaching_periods, periods)?;
            (Some(start), Some(end))
        }
        None => (None, None),
    };
    let time = |field: &str, of_periods: Option<&str>| {
        text(row, field)
            .or(of_periods)
            .map(|raw| {
                canonical_clock(raw)
                    .ok_or_else(|| RuleError::InvalidInput("Override time is invalid.".into()))
            })
            .transpose()
    };
    Ok((time("startTime", start)?, time("endTime", end)?))
}

/// The user's mark on a class session: an exam or quiz takes the class's
/// place, a cancelled class stays visible to undo, and `class` runs anyway.
fn mark(block: &mut Occurrence, change: &Value) {
    match text(change, "mark") {
        Some("cancelled") => block.cancelled = Some(true),
        Some(mark @ ("exam" | "quiz")) => {
            block.kind = OccurrenceKind::Exam;
            block.cancelled = None;
            block.quiz = (mark == "quiz").then_some(true);
        }
        Some("class") => block.cancelled = None,
        _ => {}
    }
}
