//! The timetable and what hangs on it: the academic calendar, the classes and
//! exams of a day, alternating classes, the rooms, the assignments' timeline,
//! the lesson each class is, and the reminders they all give.
pub mod calendar;
pub mod credits;
pub mod grades;
pub mod lms_placements;
pub mod tasks;

pub mod course_rooms;
pub mod course_scope;
pub mod plan_rows;
pub mod school_reads;

pub mod agenda_layout;
pub mod alternation;
pub mod axis;
pub mod class_room;
pub mod exams;
pub mod lesson_plan;
pub mod occurrence;

pub mod reminders;

pub mod session_diff;
