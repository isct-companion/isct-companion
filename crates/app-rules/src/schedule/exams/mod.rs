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

pub use adoption::adopted_exam_override;
pub(crate) use adoption::existing_override;
pub use correction::recorded_exam;
pub use edit::{
    corrected_exam_override, correction_changes_exam, marked_session_override,
    removed_exam_override, session_room_override, ExamCorrection,
};
pub use link::{exam_association, linked_exam_override, ExamAssociation, ExamLinkCourse};
#[cfg(test)]
pub(crate) use list::upcoming_exams;
pub use list::{exam_terms, exam_views};
pub(crate) use list::{
    exam_terms_reaching, published_exam_views, published_sessions_by_date, quizzes_count,
    today_exams, years_reaching,
};
pub(crate) use published::exam_term;
pub use view::{ExamConflict, ExamSchedule, ExamView};
