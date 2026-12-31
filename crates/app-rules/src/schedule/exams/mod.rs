//! Published exams and personal corrections, shared by lists, agendas and reminders.
//!
//! A personal correction stores only the fields that differ from the published
//! record, so a later source correction still reaches every field the user did
//! not change. The course link is stored beside those fields but edited apart.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

// Lowest first: a file uses only those above it. The blank lines keep rustfmt
// from sorting them.
mod view;

mod published;

mod correction;

mod adoption;

mod marked_class;

mod list;

mod stored_row;

mod link;

mod edit;

pub use adoption::effective_change;
pub(crate) use adoption::own_row;
pub use correction::recorded_exam;
pub use edit::{
    corrected_exam_override, correction_changes_exam, marked_session_override,
    removed_exam_override, ExamCorrection,
};
pub use link::{exam_association, linked_exam_override, ExamAssociation, ExamLinkCourse};
#[cfg(test)]
pub(crate) use list::upcoming_exams;
pub use list::{exam_terms, exam_views};
pub(crate) use list::{
    exam_terms_reaching, published_exam_views, published_sessions_by_date, quizzes_count,
    today_exams, years_reaching,
};
pub use view::{ExamConflict, ExamSchedule, ExamView};

/// Whether `key` names a row of the exam timetable, published now or kept by
/// a correction (`reference:<table>:<id>`), whose corrections stay in
/// `scheduleOverrides`, rather than a class session, whose changes are
/// session records (slotledger `ftq4h5`).
pub fn is_exam_key(school: &crate::schedule::school_reads::SchoolReads, key: &str) -> bool {
    key.starts_with("reference:") || published::published_row(school, key).is_some()
}
