//! The TypeScript declarations of the read models and what they carry, in the
//! order the generated file lists them.
use crate::announcements::{
    AnnouncementLink, AnnouncementSeverity, AnnouncementView, AnnouncementsView,
};
use crate::schedule::alternation::ClassGroupChoice;
use crate::schedule::axis::TimetableAxis;
use crate::schedule::calendar::{AcademicYearCalendar, QuarterRange, TimetableYear};
use crate::schedule::class_room::{ClassRoom, RoomConflict};
use crate::schedule::course_scope::{CoursePlacementActions, CourseTimetableControl};
use crate::schedule::exams::{ExamAssociation, ExamView};
use crate::schedule::lesson_plan::{
    ClassDayDraft, ClassDayEdit, ClassLesson, ClassStatus, DayMark, LessonAnchor, LessonSource,
};
use crate::schedule::occurrence::{
    FieldReview, GridSlot, Occurrence, OccurrenceKind, PlanningWeek, ReviewLesson,
    ScheduleIntensiveDay, SessionDecision, SessionField, SessionIssue, SessionMark, SessionReview,
};
use crate::schedule::tasks::{
    AssignmentState, CountdownTone, HandInAvailability, TaskDeadlineView, TaskView,
};
use crate::schedule::{
    alternation, axis, calendar, class_room, exams, occurrence, reminders, tasks,
};
use crate::views::assignment_board::AssignmentBoard;
use crate::views::course_content::{ClassDaysView, CourseContent};
use crate::views::course_detail::{AssignmentDetail, CourseDetail, CourseKey};
use crate::views::event_form::{EventDraft, NewEventDraft};
use crate::views::exam_courses::ExamCourseList;
use crate::views::ics::CalendarExportScope;
use crate::views::lecture_list::LectureList;
use crate::views::overview::{AcademicYearIndex, WorkspaceOverview};
use crate::views::preferences::{NotificationChoices, Preference, Preferences, StudyProfileView};
use crate::views::query::{WorkspaceQuery, WorkspaceQueryResult};
use crate::views::search::{CourseSearch, LectureSearch};
use crate::views::timetable::{DatedAgenda, TimetablePage};
use crate::views::today::{RecentKind, TodayClass, TodayDay, TodayPhase, TodayView};
use crate::views::today_agenda::TodayAgenda;
use crate::views::{
    assignment_board, course_content, course_detail, exam_courses, lecture_list, lms_html,
    preferences, syllabus, today, today_agenda,
};
use crate::workspace::checks::{CourseCheck, EventCheck, EventProblem, MeetingProblem};
use crate::workspace::class_groups::ClassGroup;
use crate::workspace::dates::Term;
use crate::workspace::notifications::{AssignmentLeadOptions, ReminderLeadOptions};
use crate::workspace::periods::TeachingPeriod;
use ts_rs::TS;

pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    vec![
        TeachingPeriod::decl(cfg),
        TimetableAxis::decl(cfg),
        axis::AxisStop::decl(cfg),
        axis::AxisRow::decl(cfg),
        Term::decl(cfg),
        calendar::TeachingRange::decl(cfg),
        QuarterRange::decl(cfg),
        calendar::CalendarDayView::decl(cfg),
        calendar::QuarterView::decl(cfg),
        AcademicYearCalendar::decl(cfg),
        calendar::TimetableWeek::decl(cfg),
        calendar::TimetableQuarter::decl(cfg),
        TimetableYear::decl(cfg),
        CalendarExportScope::decl(cfg),
        ClassGroup::decl(cfg),
        alternation::Turn::decl(cfg),
        alternation::Alternation::decl(cfg),
        alternation::PairedCourse::decl(cfg),
        alternation::ClassGroupCourse::decl(cfg),
        alternation::ClassGroupSession::decl(cfg),
        ClassGroupChoice::decl(cfg),
        OccurrenceKind::decl(cfg),
        SessionMark::decl(cfg),
        GridSlot::decl(cfg),
        Occurrence::decl(cfg),
        reminders::NotificationPriority::decl(cfg),
        ReminderLeadOptions::decl(cfg),
        Preferences::decl(cfg),
        NotificationChoices::decl(cfg),
        Preference::decl(cfg),
        preferences::SiteStyle::decl(cfg),
        preferences::SiteStyleSource::decl(cfg),
        StudyProfileView::decl(cfg),
        AssignmentLeadOptions::decl(cfg),
        DatedAgenda::decl(cfg),
        occurrence::PlanningDay::decl(cfg),
        occurrence::CourseConflict::decl(cfg),
        PlanningWeek::decl(cfg),
        occurrence::EventCarryOver::decl(cfg),
        CourseDetail::decl(cfg),
        syllabus::SyllabusPart::decl(cfg),
        syllabus::CourseSyllabus::decl(cfg),
        syllabus::SyllabusView::decl(cfg),
        syllabus::SyllabusGradingItem::decl(cfg),
        syllabus::SyllabusLesson::decl(cfg),
        syllabus::SyllabusBook::decl(cfg),
        syllabus::SyllabusCourse::decl(cfg),
        AssignmentDetail::decl(cfg),
        AssignmentState::decl(cfg),
        HandInAvailability::decl(cfg),
        CourseContent::decl(cfg),
        course_content::LessonContent::decl(cfg),
        ClassLesson::decl(cfg),
        ClassStatus::decl(cfg),
        ClassDayDraft::decl(cfg),
        ClassDayEdit::decl(cfg),
        DayMark::decl(cfg),
        ClassDaysView::decl(cfg),
        LessonAnchor::decl(cfg),
        LessonSource::decl(cfg),
        course_content::LessonItem::decl(cfg),
        course_content::LessonItemKind::decl(cfg),
        course_content::CoursePost::decl(cfg),
        lms_html::LmsTextVariants::decl(cfg),
        course_detail::AssignmentAttachment::decl(cfg),
        course_detail::CourseMeeting::decl(cfg),
        course_detail::CourseRoom::decl(cfg),
        <CourseKey as TS>::decl(cfg),
        ExamView::decl(cfg),
        exams::ExamSchedule::decl(cfg),
        exams::ExamConflict::decl(cfg),
        exams::ExamLinkCourse::decl(cfg),
        ExamAssociation::decl(cfg),
        LectureSearch::decl(cfg),
        CourseSearch::decl(cfg),
        NewEventDraft::decl(cfg),
        EventDraft::decl(cfg),
        ClassRoom::decl(cfg),
        class_room::RoomScope::decl(cfg),
        class_room::RoomSlot::decl(cfg),
        RoomConflict::decl(cfg),
        EventCheck::decl(cfg),
        CourseCheck::decl(cfg),
        MeetingProblem::decl(cfg),
        EventProblem::decl(cfg),
        CountdownTone::decl(cfg),
        TaskDeadlineView::decl(cfg),
        tasks::DeadlineState::decl(cfg),
        tasks::CountdownUnit::decl(cfg),
        tasks::CountdownComponent::decl(cfg),
        tasks::AssignmentGroups::decl(cfg),
        TaskView::decl(cfg),
        TodayPhase::decl(cfg),
        TodayClass::decl(cfg),
        TodayDay::decl(cfg),
        today::DeadlineItem::decl(cfg),
        today::MaterialItem::decl(cfg),
        today::RecentItem::decl(cfg),
        RecentKind::decl(cfg),
        TodayView::decl(cfg),
        AnnouncementSeverity::decl(cfg),
        AnnouncementLink::decl(cfg),
        AnnouncementView::decl(cfg),
        AnnouncementsView::decl(cfg),
        assignment_board::DeadlineGroups::decl(cfg),
        AssignmentBoard::decl(cfg),
        AcademicYearIndex::decl(cfg),
        CourseTimetableControl::decl(cfg),
        CoursePlacementActions::decl(cfg),
        WorkspaceOverview::decl(cfg),
        exam_courses::ExamCourse::decl(cfg),
        ExamCourseList::decl(cfg),
        lecture_list::LectureCourse::decl(cfg),
        lecture_list::LectureMeeting::decl(cfg),
        lecture_list::LectureExamGroups::decl(cfg),
        LectureList::decl(cfg),
        TimetablePage::decl(cfg),
        TodayAgenda::decl(cfg),
        today_agenda::AgendaDate::decl(cfg),
        today_agenda::AgendaRow::decl(cfg),
        today_agenda::AgendaStatus::decl(cfg),
        today_agenda::AgendaDayKind::decl(cfg),
        ScheduleIntensiveDay::decl(cfg),
        SessionIssue::decl(cfg),
        SessionField::decl(cfg),
        FieldReview::decl(cfg),
        ReviewLesson::decl(cfg),
        SessionReview::decl(cfg),
        SessionDecision::decl(cfg),
        WorkspaceQuery::decl(cfg),
        WorkspaceQueryResult::decl(cfg),
    ]
}
