//! The schedule's rules and read models live in `app_rules` (`schedule`,
//! `views`); this module runs queries for this app and re-exports the
//! reminder ports from the jobs that deliver them.
pub(crate) use app_jobs::reminders;

pub use app_rules::error::RuleError as ScheduleError;
#[cfg(feature = "agent")]
pub(crate) use app_rules::schedule::alternation::{Alternation, PairedCourse};
pub use app_rules::schedule::calendar::TimetableYear;
pub(crate) use app_rules::schedule::class_room;
pub use app_rules::schedule::class_room::{ClassRoom, RoomConflict, RoomScope, RoomSlot};
pub(crate) use app_rules::schedule::course_scope::planned_courses;
pub use app_rules::schedule::course_scope::{CoursePlacementActions, CourseTimetableControl};
pub(crate) use app_rules::schedule::exams::{
    adopted_exam_override, corrected_exam_override, correction_changes_exam, linked_exam_override,
    marked_session_override, removed_exam_override, session_room_override, ExamCorrection,
};
#[cfg(feature = "agent")]
pub(crate) use app_rules::schedule::exams::{
    exam_terms, exam_views, ExamConflict, ExamSchedule, ExamView,
};
pub(crate) use app_rules::schedule::lesson_plan::{
    class_day_span, course_classes, drafted_extra_dates, same_class as same_lesson_class,
    stored_marks as stored_lesson_marks, with_class_draft,
};
pub use app_rules::schedule::lesson_plan::{
    ClassDayDraft, ClassDayEdit, ClassLesson, ClassStatus, DayMark, LessonAnchor, LessonSource,
};
#[cfg(feature = "agent")]
pub(crate) use app_rules::schedule::occurrence::problems::{schedule_problems, ScheduleProblem};
pub use app_rules::schedule::occurrence::PlanningWeek;
pub use app_rules::schedule::occurrence::ScheduleIntensiveDay;
#[cfg(feature = "operations")]
pub(crate) use app_rules::schedule::occurrence::SessionMark;
pub(crate) use app_rules::schedule::occurrence::{extra_class_dates, OccurrenceKind};
#[cfg(feature = "agent")]
pub(crate) use app_rules::schedule::occurrence::{scheduled_courses, Occurrence};
#[cfg(test)]
pub(crate) use app_rules::schedule::reminders::notification_plan;
pub(crate) use app_rules::schedule::reminders::REMINDER_FIELDS;
pub use app_rules::schedule::reminders::{NotificationItem, NotificationPlan};
pub(crate) use app_rules::schedule::school_reads::SchoolReads;
pub(crate) use app_rules::schedule::tasks::HandInAvailability;
pub use app_rules::schedule::tasks::TaskView;
#[cfg(feature = "agent")]
pub(crate) use app_rules::schedule::tasks::{
    assignment_submitted, deadline_passed, due_at, missed_lately,
};
pub use app_rules::views::assignment_board::AssignmentBoard;
#[cfg(test)]
pub(crate) use app_rules::views::course_content::class_days as preview_class_days;
pub use app_rules::views::course_content::{ClassDaysView, CourseContent};
#[cfg(feature = "agent")]
pub(crate) use app_rules::views::course_detail::course_detail;
pub use app_rules::views::course_detail::CourseDetail;
pub(crate) use app_rules::views::course_detail::{assignment_detail, AssignmentDetail};
pub use app_rules::views::event_form::{EventDraft, NewEventDraft};
pub use app_rules::views::overview::{AcademicYearIndex, WorkspaceOverview};
#[cfg(test)]
pub(crate) use app_rules::views::preferences::{
    preferences as phone_preferences, site_style_source,
};
pub use app_rules::views::preferences::{
    NotificationChoices, Preference, Preferences, SiteStyle, SiteStyleSource, StudyProfileView,
};
pub(crate) use app_rules::views::query::{loaded_fields, reads_of};
pub use app_rules::views::query::{WorkspaceQuery, WorkspaceQueryResult};
pub(crate) use app_rules::views::search::subject_codes;
pub use app_rules::views::search::{CourseSearch, LectureSearch};
pub(crate) use app_rules::views::timetable::calendar_between;
pub use app_rules::views::timetable::DatedAgenda;
#[cfg(feature = "agent")]
pub(crate) use app_rules::views::today::classes_on;
pub(crate) use app_rules::views::today::{
    recent_key, recent_version, unseen_recent, RecentKind, RECENT_DAYS,
};
#[cfg(feature = "ts")]
pub use app_rules::views::typescript::declarations;
pub use app_rules::views::widgets;
pub use app_rules::workspace::checks::{CourseCheck, EventCheck, EventProblem, MeetingProblem};
pub(crate) use app_rules::workspace::class_groups::{validate_semester, ClassGroup};
pub(crate) use app_rules::workspace::colors::event_color;
pub use app_rules::workspace::colors::COURSE_PALETTE;
#[allow(unused_imports)] // Old paths until the layer cutover.
pub(crate) use app_rules::workspace::dates::{japan_today, Term};
pub use app_rules::workspace::notifications::{reminder_lead_options, ReminderLeadOptions};
pub use app_rules::workspace::periods::{default_teaching_periods, TeachingPeriod};
#[cfg(feature = "agent")]
pub(crate) use app_rules::workspace::records::visible;
#[cfg(feature = "desktop-workspaces")]
pub(crate) use app_rules::workspace::records::{array, not_deleted};
pub(crate) use app_rules::workspace::records::{text, visible_by_id};
pub use reminders::{NotificationSink, NotificationSinkError, ReminderError};
pub(crate) use reminders::{ReminderChanges, ReminderService};
#[cfg(feature = "mobile-reminders")]
pub use reminders::{ReminderDeliveryPlan, ReminderPort, ReminderPortFacts, ReminderReceipt};

use serde_json::Value;

/// `request` evaluated over `workspace` and the school records read with it, as
/// of now and for this build.
pub fn query(
    workspace: &Value,
    school: &SchoolReads,
    request: WorkspaceQuery,
) -> Result<WorkspaceQueryResult, ScheduleError> {
    app_rules::views::query::query(
        workspace,
        school,
        request,
        crate::clock::now(),
        crate::announcements::running_app(),
    )
}
