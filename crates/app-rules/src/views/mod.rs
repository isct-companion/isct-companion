//! The read models the pages show, each computed from the workspace document,
//! the school records read with it and the moment it is asked at.
pub mod course_detail;
pub mod lms_html;
pub mod search;
pub mod syllabus;
pub mod timetable;

pub mod course_content;
pub mod event_form;
pub mod ics;
pub mod overview;
pub mod preferences;

pub mod assignment_board;
pub mod exam_courses;
pub mod lecture_list;
pub mod today;
pub mod today_agenda;

pub(crate) mod records;
pub mod widgets;

pub mod query;
#[cfg(feature = "ts")]
pub mod typescript;

#[cfg(test)]
#[path = "../tests/views.rs"]
pub(crate) mod tests;
