//! The person's change to one class session, as `scheduleOverrides` stores it,
//! and what the session becomes with it.
use super::contracts::{Occurrence, OccurrenceKind};
use crate::error::RuleError;
use crate::workspace::contracts::{ScheduleChange, SessionExam, TargetKind};
use crate::workspace::periods::{canonical_clock, clock_for_periods, TeachingPeriod};
use crate::workspace::session_mark::SessionMark;

impl ScheduleChange {
    /// Whether this changes a class session. Rows written without `targetKind`
    /// name a session too; `exam` rows belong to the exam timetable.
    pub(crate) fn names_session(&self) -> bool {
        !self.names_exam()
    }

    /// Whether this corrects a row of the exam timetable.
    pub(crate) fn names_exam(&self) -> bool {
        self.target_kind
            .as_ref()
            .is_some_and(|kind| *kind == TargetKind::Exam)
    }

    /// The day a session's record puts it on: a marked exam's own date, else
    /// the class's corrected one.
    pub(crate) fn session_date(&self) -> Option<&str> {
        let marked = matches!(self.known_mark(), Some(SessionMark::Exam | SessionMark::Quiz));
        let exam = self.exam.as_ref().filter(|_| marked);
        exam.and_then(|exam| exam.date.as_deref())
            .or(self.date.as_deref())
    }
}

/// The session with the person's `change`: hidden, or moved and re-roomed,
/// then marked, then given the marked exam's own date, time and room over the
/// class's. A correction that cannot be read leaves the session as it was;
/// `schedule_problems` reports the record.
pub(super) fn changed(
    mut block: Occurrence,
    change: &ScheduleChange,
    teaching_periods: &[TeachingPeriod],
) -> Option<Occurrence> {
    if change.hidden {
        return None;
    }
    if correct(&mut block, &Correction::of_class(change), teaching_periods).is_ok() {
        mark(&mut block, change.known_mark());
        let exam = change.exam.as_ref();
        if let Some(exam) = exam.filter(|_| block.kind == OccurrenceKind::Exam) {
            // Left at the class's date, time and room when it cannot be read.
            correct(&mut block, &Correction::of_exam(exam), teaching_periods).ok();
        }
    }
    Some(block)
}

/// The fields a change gives the class, or a marked exam gives itself.
#[derive(Default)]
struct Correction<'a> {
    date: Option<&'a str>,
    periods: Option<(u8, u8)>,
    start_time: Option<&'a str>,
    end_time: Option<&'a str>,
    room: Option<&'a str>,
    title: Option<&'a str>,
    course_id: Option<&'a str>,
}

impl<'a> Correction<'a> {
    fn of_class(change: &'a ScheduleChange) -> Self {
        Self {
            date: change.date.as_deref(),
            periods: change.periods,
            start_time: change.start_time.as_deref(),
            end_time: change.end_time.as_deref(),
            room: change.room.as_deref(),
            title: change.title.as_deref(),
            course_id: change.course_id.as_deref(),
        }
    }

    fn of_exam(exam: &'a SessionExam) -> Self {
        Self {
            date: exam.date.as_deref(),
            start_time: exam.start_time.as_deref(),
            end_time: exam.end_time.as_deref(),
            room: exam.room.as_deref(),
            ..Self::default()
        }
    }

    /// The start and the end it gives, its own times before those of its
    /// periods.
    fn clock(
        &self,
        teaching_periods: &[TeachingPeriod],
    ) -> Result<(Option<String>, Option<String>), RuleError> {
        let (start, end) = match self.periods {
            Some((first, last)) => {
                let (start, end) = clock_for_periods(teaching_periods, [first, last])?;
                (Some(start), Some(end))
            }
            None => (None, None),
        };
        let time = |raw: Option<&str>| {
            raw.map(|raw| {
                canonical_clock(raw)
                    .ok_or_else(|| RuleError::InvalidInput("Override time is invalid.".into()))
            })
            .transpose()
        };
        Ok((time(self.start_time.or(start))?, time(self.end_time.or(end))?))
    }
}

/// Puts the fields `given` on the block: all of them, or none when its times
/// cannot be read.
fn correct(
    block: &mut Occurrence,
    given: &Correction<'_>,
    teaching_periods: &[TeachingPeriod],
) -> Result<(), RuleError> {
    let (start, end) = given.clock(teaching_periods)?;
    if let Some(date) = given.date.filter(|date| *date != block.date) {
        block.date = date.into();
        // Moved to another day, it takes place there, whatever cancelled it
        // on its own day.
        block.cancelled = None;
    }
    if let Some(title) = given.title {
        block.title = title.into();
    }
    if let Some(room) = given.room.filter(|room| *room != block.room) {
        block.room = room.into();
        block.room_label = room.into();
        block.room_place = None;
    }
    if let Some(course_id) = given.course_id {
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

/// The user's mark on a class session: an exam or quiz takes the class's
/// place, a cancelled class stays visible to undo, and `class` runs anyway.
fn mark(block: &mut Occurrence, mark: Option<SessionMark>) {
    match mark {
        Some(SessionMark::Cancelled) => block.cancelled = Some(true),
        Some(SessionMark::Exam | SessionMark::Quiz) => {
            block.kind = OccurrenceKind::Exam;
            block.cancelled = None;
            block.quiz = (mark == Some(SessionMark::Quiz)).then_some(true);
        }
        Some(SessionMark::Class) => block.cancelled = None,
        None => {}
    }
}
