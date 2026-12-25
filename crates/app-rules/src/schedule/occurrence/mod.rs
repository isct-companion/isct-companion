//! What takes place on a date: the classes, exams and weekly events of a term,
//! with the person's edits of single sessions.
mod contracts;

mod times;

mod conflicts;
mod courses;
mod events;

mod change;

mod sessions;

mod day;
mod lessons;
pub use lessons::{
    class_days_write, conversion_time, convert_legacy_sessions, own_room, person_layer,
    review_write, session_reviews, session_undo, session_write, stamps, LegacyRows, RecordWrites,
    SessionChange, SessionConversion, SessionWrite, StoredHistory, StoredRow,
};
pub(crate) use lessons::{exam_room, keeps_own_room, recorded_lessons, resolved_session};
mod planning;
#[cfg(any(test, feature = "agent"))]
pub mod problems;

pub(crate) use conflicts::{mark_conflicts, overlap};
pub use contracts::{
    FieldReview, GridSlot, Occurrence, OccurrenceKind, ReviewLesson, ScheduleIntensiveDay,
    SessionDecision, SessionField, SessionIssue, SessionMark, SessionReview,
};
pub(crate) use courses::covering_meetings;
pub use courses::scheduled_courses;
#[cfg(test)]
pub(crate) use day::occurrences_on_date;
pub(crate) use day::AgendaOptions;
pub(crate) use events::personal_occurrences;
pub use planning::PlanningWeek;
pub(crate) use planning::{planning_week, week_length};
#[cfg(feature = "ts")]
pub(crate) use planning::{CourseConflict, EventCarryOver, PlanningDay};
pub use sessions::{key_date, session_with};
pub(crate) use sessions::{weekly_meeting, CourseSessions};
pub(crate) use times::intensive_days;
