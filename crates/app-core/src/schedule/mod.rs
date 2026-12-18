//! Calendar and schedule read models shared by every application shell.

mod agenda_layout;
pub(crate) mod alternation;
mod assignment_board;
mod calendar;
mod civil;
pub(crate) mod class_room;
mod colors;
mod course_content;
mod course_detail;
mod course_scope;
pub(crate) use course_scope::planned_courses;
mod credits;
mod event_draft;
mod exam_courses;
mod exams;
mod ics;
pub(crate) mod lms_html;
mod occurrence;
mod preferences;
mod profile_validation;
mod range;
mod reminders;
#[cfg(test)]
pub(crate) use preferences::preferences as phone_preferences;
#[cfg(test)]
pub(crate) use preferences::site_style_source;
pub use preferences::{
    NotificationChoices, Preference, Preferences, SiteStyle, SiteStyleSource, StudyProfileView,
};
pub(crate) use reminders::{assignment_lead_minutes, notification_preferences};
pub use reminders::{reminder_lead_options, ReminderLeadOptions};
mod lecture_list;
mod lesson_plan;
#[cfg(test)]
pub(crate) use course_content::class_days as preview_class_days;
pub use course_content::ClassDaysView;
pub(crate) use lesson_plan::{
    class_day_span, course_classes, drafted_extra_dates, same_class as same_lesson_class,
    stored_marks as stored_lesson_marks, with_class_draft,
};
pub use lesson_plan::{
    ClassDayDraft, ClassDayEdit, ClassLesson, ClassStatus, DayMark, LessonAnchor, LessonSource,
};
mod requests;
mod school;
mod search;
mod tasks;
mod today;
mod today_agenda;
pub mod widgets;

#[cfg(test)]
#[path = "../tests/schedule.rs"]
mod tests;

mod timing;

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
#[cfg(feature = "ts")]
use ts_rs::TS;

pub use calendar::TimetableYear;
pub(crate) use civil::{add_days, japan_today, parse_civil_date, tokyo_date, Term};
pub use class_room::{ClassRoom, RoomConflict, RoomScope, RoomSlot};
pub(crate) use colors::is_hex_color;
pub use colors::COURSE_PALETTE;
pub(crate) use course_content::course_content;
pub use course_content::CourseContent;
pub(crate) use course_detail::files_of;
pub use course_detail::CourseDetail;
pub(crate) use course_scope::placement_terms;
pub(crate) use course_scope::{course_terms, term_courses};
pub(crate) use credits::declared_term_credits;
pub(crate) use event_draft::event_problem;
pub use event_draft::{EventCheck, EventDraft, EventProblem, NewEventDraft};
pub(crate) use exam_courses::ExamCourseList;
pub(crate) use exams::{
    adopted_exam_override, corrected_exam_override, correction_changes_exam, exam_association,
    exam_views, linked_exam_override, marked_session_override, recorded_exam,
    removed_exam_override, session_room_override, ExamCorrection,
};
pub(crate) use exams::{ExamAssociation, ExamView};
pub(crate) use ics::{export_quarter_ics, CalendarExportScope};
pub(crate) use lecture_list::LectureList;
pub(crate) use occurrence::extra_class_dates;
#[cfg(test)]
pub(crate) use occurrence::occurrences_on_date;
pub use occurrence::PlanningWeek;
pub(crate) use occurrence::{key_date, session_with};
pub(crate) use range::{calendar_between, TimetablePage};
// Named by callers building a `WorkspaceQuery::TimetableWeeks`.
pub(crate) use assignment_board::assignment_board;
pub use assignment_board::AssignmentBoard;
#[cfg(any(test, feature = "agent"))]
pub(crate) use occurrence::schedule_problems;
#[cfg(feature = "agent")]
pub(crate) use occurrence::ScheduleProblem;
pub(crate) use reminders::ReminderChanges;
pub(crate) use requests::ColorCourse;
pub(crate) use school::SchoolReads;
pub(crate) use school::{CatalogEntry, ExamTimetable};
pub(crate) use search::subject_codes;
pub use search::{CourseSearch, LectureSearch};
#[cfg(any(test, feature = "mobile-reminders"))]
pub(crate) use tasks::assignment_state;
pub use tasks::TaskView;
pub(crate) use tasks::{assignment_submitted, deadline_passed, due_at};
#[cfg(test)]
use timing::timetable_axis;
pub(crate) use timing::{clock_for_periods, course_check, validate_period_range};
pub use timing::{CourseCheck, MeetingProblem};
#[cfg(feature = "agent")]
pub(crate) use today::classes_on;
pub(crate) use today::{recent_key, recent_version, unseen_recent, RECENT_DAYS};
pub(crate) use today_agenda::TodayAgenda;
pub(crate) use {
    alternation::class_group_choices, alternation::takes_turns, alternation::validate_class_groups,
    alternation::validate_semester, alternation::ClassGroup, alternation::ClassGroupChoice,
};
#[cfg(feature = "agent")]
pub(crate) use {
    alternation::Alternation, alternation::PairedCourse, exams::ExamConflict, exams::ExamSchedule,
};
pub(crate) use {
    calendar::academic_term_for_date, calendar::academic_year_calendar,
    calendar::AcademicYearCalendar, calendar::QuarterRange,
};
pub(crate) use {colors::display_color, colors::event_color};
pub(crate) use {
    course_detail::assignment_detail, course_detail::course_detail, course_detail::AssignmentDetail,
};
pub(crate) use {
    occurrence::intensive_days, occurrence::planning_week, occurrence::resolve_day_agenda,
    occurrence::scheduled_courses, occurrence::validate_academic_profile,
    occurrence::AgendaOptions, occurrence::GridSlot, occurrence::Occurrence,
    occurrence::OccurrenceKind, occurrence::SessionMark,
};
pub use {
    reminders::glance, reminders::NotificationItem, reminders::NotificationPlan,
    reminders::NotificationSink, reminders::NotificationSinkError, reminders::ReminderError,
};
pub(crate) use {
    reminders::notification_plan,
    reminders::GlanceSnapshot,
    reminders::NotificationLocale,
    reminders::ReminderService,
    reminders::DEFAULT_ASSIGNMENT_LEADS,
    reminders::{DEFAULT_CLASS_LEAD_MINUTES, DEFAULT_EXAM_LEAD_MINUTES},
};
#[cfg(any(test, feature = "mobile-reminders"))]
pub use {
    reminders::ReminderDeliveryPlan, reminders::ReminderPort, reminders::ReminderPortFacts,
    reminders::ReminderReceipt,
};
pub(crate) use {
    tasks::deadline_view, tasks::task_view, tasks::AssignmentState, tasks::HandInAvailability,
    tasks::TaskDeadlineView,
};
pub use {timing::default_teaching_periods, timing::TeachingPeriod};
pub(crate) use {
    timing::teaching_periods, timing::validate_teaching_periods, timing::TimetableAxis,
};
pub(crate) use {
    today::today_view, today::RecentKind, today::TodayClass, today::TodayPhase, today::TodayView,
};

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum ScheduleError {
    #[error("Exam is no longer available.")]
    ExamUnavailable,
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Compatibility(String),
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "cli", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgendaRequestOptions {
    #[serde(default)]
    pub include_personal: Option<bool>,
    #[serde(default)]
    pub include_cancelled_courses: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub courses: Option<Vec<Value>>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub events: Option<Vec<Value>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "cli", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorkspaceQuery {
    Announcements,
    TeachingPeriods,
    WorkspaceOverview {
        term: String,
    },
    SubscriptionViews,
    PlanningWeek {
        term: String,
    },
    AcademicYears {
        date: String,
        selected_year: i32,
    },
    TaskView {
        now: String,
    },
    /// Today: phase, hero and sections for this moment.
    Today {
        now: String,
    },
    /// The selected date's agenda, with the surrounding week for navigation.
    TodayAgenda {
        date: Option<String>,
        now: String,
    },
    /// Timetable weeks and their axes: classes, exams and personal events,
    /// Monday to Friday and the weekend days each week reaches. Reach counts
    /// weeks on either side.
    TimetableWeeks {
        monday: String,
        reach: u8,
    },
    /// Phone assignment lists. Without a term the archive covers every quarter.
    AssignmentBoard {
        now: String,
        #[serde(default)]
        term: Option<String>,
    },
    /// A course's page. Exams over at `now` are left out.
    CourseDetail {
        course_id: String,
        now: String,
    },
    /// A course's LMS content lesson by lesson.
    CourseContent {
        course_id: String,
        now: String,
    },
    /// A course's class days as `draft` would leave them, numbered: the
    /// class-days editor's preview (slotledger `3eb157`).
    ClassDays {
        course_id: String,
        now: String,
        #[serde(default)]
        draft: ClassDayDraft,
        /// A change to make to `draft` first; the view carries the result.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        edit: Option<ClassDayEdit>,
    },
    /// What a search inside one course's content finds.
    CourseSearch {
        course_id: String,
        query: String,
    },
    DeadlineDisplay {
        at: String,
        now: String,
    },
    /// One assignment with its LMS text and files, for an in-app page.
    AssignmentDetail {
        assignment_id: String,
    },
    ExamAssociation {
        exam_key: String,
        course_id: Option<String>,
    },
    LectureSearch {
        term: Option<String>,
        query: String,
    },
    LectureList {
        term: String,
        now: String,
    },
    DayAgenda {
        term: String,
        date: String,
        #[serde(default)]
        options: AgendaRequestOptions,
    },
    CalendarState {
        date: String,
    },
    QuarterRange {
        term: String,
    },
    ScheduledCourses {
        term: String,
    },
    /// This quarter's enrolled courses, for opening their past exams.
    ExamCourses,
    AcademicYear {
        year: i32,
    },
    /// Every week of an academic year with its quarter, for the timetable's
    /// time picker.
    TimetableYear {
        year: i32,
    },
    QuarterIcs {
        term: String,
        #[serde(default)]
        scope: CalendarExportScope,
        generated_at: String,
    },
    DeclaredCredits {
        term: String,
    },
    DisplayColor {
        course: ColorCourse,
    },
    IntensiveDays {
        from: String,
        to: String,
        periods: [u8; 2],
    },
    ValidateAcademicProfile {
        #[cfg_attr(feature = "cli", schemars(with = "Value"))]
        profile: crate::contracts::AcademicProfile,
    },
    AcademicTermForDate {
        date: String,
        #[cfg_attr(feature = "cli", schemars(with = "Value"))]
        profile: crate::contracts::AcademicProfile,
    },
    /// A new weekly event added for the civil `date` (today, or a dated
    /// timetable cell); `weekday` (1 = Monday) for a column without dates,
    /// `periods` for a cell.
    NewEventDraft {
        date: String,
        #[serde(default)]
        weekday: Option<u8>,
        #[serde(default)]
        periods: Option<[u8; 2]>,
    },
    /// The form for the stored weekly event `id`.
    EventDraft {
        id: String,
    },
    /// The form for the room of the class session `key` (`Occurrence::key`)
    /// names, offered where `Occurrence::room_editable` is set.
    ClassRoom {
        key: String,
    },
    /// Whether a course's meetings can be saved, as saving judges them.
    CourseCheck {
        #[cfg_attr(feature = "cli", schemars(with = "Value"))]
        meetings: Vec<crate::contracts::Meeting>,
    },
    /// Whether a weekly event's form can be saved, as saving judges it.
    EventCheck {
        title: String,
        days: Vec<u8>,
        start_time: String,
        end_time: String,
        /// The colour the form picked, when it picks one.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        color: Option<String>,
    },
    Glance {
        now: String,
    },
    NotificationPlan {
        now: String,
        horizon: String,
        #[serde(default)]
        locale: Option<NotificationLocale>,
    },
    /// Semesters with 物理学演習・実験 and the red/white group of each.
    ClassGroups {
        today: String,
    },
    /// Workspace records as stored, only the fields named (e.g. `settings`,
    /// `plans`), for a page that edits them; settings, terms and the current
    /// term come with every answer.
    Records {
        fields: Vec<String>,
    },
    /// The settings a phone shows, typed.
    Preferences,
    /// The CSS and script a school site's pages take, for the desktop's
    /// editor; the phones only switch and reset them.
    SiteStyleSource {
        site: SchoolSite,
    },
    /// The study history the phones' study-profile screen edits.
    StudyProfile,
}

use crate::announcements::AnnouncementsView;
use crate::lifecycle::SchoolSite;
use crate::workspace_changes::WorkspaceChange::{self, *};

/// Dated agendas: courses and everything else placed on a day.
const AGENDA: &[WorkspaceChange] = &[
    Courses,
    Registrations,
    Finder,
    Calendar,
    Plans,
    Events,
    Subscriptions,
    Settings,
];
const CALENDAR: &[WorkspaceChange] = &[Calendar, Settings];
pub(crate) const REMINDER_FIELDS: &[WorkspaceChange] = &[
    Courses,
    Registrations,
    Finder,
    Calendar,
    Materials,
    Assignments,
    Plans,
    Events,
    Subscriptions,
    Settings,
    Exams,
];

impl WorkspaceQuery {
    /// The changes whose records this query's result is computed from. A
    /// shell keeps the result until a `workspace-changed` names one of them;
    /// a query of only its own input reads none.
    pub fn reads(&self) -> Vec<WorkspaceChange> {
        if let Self::Records { fields } = self {
            let mut named = fields.clone();
            named.extend(ALWAYS_RECORDS.map(str::to_owned));
            return crate::workspace_changes::feeding(&named);
        }
        let mut reads = self.fixed_reads().to_vec();
        // The exam timetable lives in `SchoolReads` and loads no field, so no
        // check can tell which answers it reaches. Every query that reads
        // more than settings, subscriptions and announcements re-runs when it
        // changes, and reads it; it changes a few times a quarter.
        if reads
            .iter()
            .any(|read| !matches!(read, Settings | Subscriptions | Freshness | Announcements))
            && !reads.contains(&Exams)
        {
            reads.push(Exams);
        }
        reads
    }

    fn fixed_reads(&self) -> &'static [WorkspaceChange] {
        match self {
            Self::Records { .. }
            | Self::Preferences
            | Self::SiteStyleSource { .. }
            | Self::StudyProfile => &[Settings],
            Self::DisplayColor { .. }
            | Self::EventCheck { .. }
            | Self::CourseCheck { .. }
            | Self::ValidateAcademicProfile { .. }
            | Self::AcademicTermForDate { .. } => &[],
            Self::EventDraft { .. } => &[Events],
            Self::TeachingPeriods
            | Self::NewEventDraft { .. }
            | Self::IntensiveDays { .. }
            | Self::AcademicYears { .. }
            | Self::CalendarState { .. }
            | Self::QuarterRange { .. }
            | Self::AcademicYear { .. }
            | Self::TimetableYear { .. } => CALENDAR,
            Self::SubscriptionViews => &[Subscriptions, Freshness, Settings],
            Self::DeclaredCredits { .. } => &[Registrations, Settings],
            Self::ScheduledCourses { .. } | Self::ExamCourses | Self::ClassGroups { .. } => {
                &[Courses, Registrations, Finder, Calendar, Plans, Settings]
            }
            Self::WorkspaceOverview { .. } => &[
                Courses,
                Registrations,
                Finder,
                Calendar,
                Grades,
                Plans,
                Settings,
            ],
            Self::LectureList { .. } => &[
                Courses,
                Registrations,
                Finder,
                Calendar,
                Grades,
                Plans,
                Events,
                Subscriptions,
                Settings,
            ],
            Self::TimetableWeeks { .. }
            | Self::PlanningWeek { .. }
            | Self::ClassRoom { .. }
            | Self::DayAgenda { .. }
            | Self::QuarterIcs { .. } => AGENDA,
            Self::ExamAssociation { .. } => {
                &[Courses, Registrations, Finder, Calendar, Plans, Settings]
            }
            Self::TaskView { .. } | Self::AssignmentBoard { .. } => &[
                Courses,
                Registrations,
                Finder,
                Calendar,
                Assignments,
                Plans,
                Settings,
            ],
            Self::DeadlineDisplay { .. } => &[],
            Self::Announcements => &[Announcements, Settings],
            Self::AssignmentDetail { .. } => &[
                Courses,
                Registrations,
                Finder,
                Calendar,
                Materials,
                Assignments,
                Settings,
            ],
            Self::LectureSearch { .. } | Self::CourseDetail { .. } => &[
                Courses,
                Registrations,
                Finder,
                Calendar,
                Materials,
                Assignments,
                Plans,
                Settings,
            ],
            Self::Today { .. }
            | Self::TodayAgenda { .. }
            | Self::CourseContent { .. }
            | Self::ClassDays { .. }
            | Self::CourseSearch { .. }
            | Self::Glance { .. } => &[
                Courses,
                Registrations,
                Finder,
                Calendar,
                Materials,
                Assignments,
                Plans,
                Events,
                Subscriptions,
                Settings,
            ],
            Self::NotificationPlan { .. } => REMINDER_FIELDS,
        }
    }
}

/// The workspace fields `queries` are computed from (`DataStore::view`). A
/// `Records` answer copies only the fields it names, besides those every
/// view carries, so it loads only those: a page asking for its settings or
/// its scheduled tasks does not merge every course again. Every other query
/// loads what its reads feed (`workspace_changes::loaded_fields`). What an
/// answer reads, and so when it is read again, is `WorkspaceQuery::reads`
/// either way.
pub(crate) fn loaded_fields(
    queries: &[WorkspaceQuery],
) -> std::collections::BTreeSet<&'static str> {
    let mut loaded = std::collections::BTreeSet::new();
    for query in queries {
        match query {
            WorkspaceQuery::Records { fields } => loaded.extend(
                fields
                    .iter()
                    .filter_map(|field| crate::workspace_changes::loadable(field)),
            ),
            query => loaded.extend(crate::workspace_changes::loaded_fields(query.reads())),
        }
    }
    loaded
}

/// The union of what `queries` read, sorted, for a page that caches them
/// together.
pub(crate) fn reads_of<'a>(
    queries: impl IntoIterator<Item = &'a WorkspaceQuery>,
) -> Vec<WorkspaceChange> {
    let mut reads: Vec<_> = queries
        .into_iter()
        .flat_map(WorkspaceQuery::reads)
        .collect();
    reads.sort();
    reads.dedup();
    reads
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct DatedAgenda {
    pub date: String,
    pub occurrences: Vec<Occurrence>,
    #[cfg_attr(feature = "ts", ts(type = "unknown | null"))]
    pub calendar_state: Option<Value>,
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub important_dates: Vec<Value>,
    pub no_classes: bool,
    pub calendar_notice: Option<String>,
    #[serde(skip)]
    pub(crate) exam_period: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CourseTimetableControl {
    Manual {
        visible: bool,
    },
    Lms {
        visible: bool,
        #[serde(rename = "canRestore")]
        can_restore: bool,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CoursePlacementActions {
    pub can_remove_plan: bool,
    /// The person made this course: every field is theirs to edit, and it can
    /// be deleted. The school sets the rest of any other course.
    pub owned: bool,
    pub timetable: Option<CourseTimetableControl>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceOverview {
    pub term: String,
    pub current_term: String,
    pub selected_term: String,
    pub today_term: String,
    pub courses_term: String,
    pub range: Option<QuarterRange>,
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub courses: Vec<Value>,
    /// The quarter's lecture roster, including courses with no meeting time.
    pub term_course_ids: Vec<String>,
    pub declared_credits: Option<f64>,
    pub term_credits: f64,
    pub colors: std::collections::BTreeMap<String, String>,
    pub enrolled_course_ids: Vec<String>,
    pub placements: std::collections::BTreeMap<String, CoursePlacementActions>,
    pub all_terms: Vec<String>,
    pub default_finder_keys: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AcademicYearIndex {
    pub current_year: i32,
    pub years: Vec<i32>,
}

// A result is built once and moved to the caller; boxing a variant would also
// change the records the native SDK generates from this enum.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum WorkspaceQueryResult {
    TeachingPeriods(Vec<TeachingPeriod>),
    WorkspaceOverview(WorkspaceOverview),
    SubscriptionViews(#[cfg_attr(feature = "ts", ts(type = "unknown"))] Value),
    PlanningWeek(PlanningWeek),
    AcademicYears(AcademicYearIndex),
    TaskView(TaskView),
    DeadlineDisplay(TaskDeadlineView),
    Today(TodayView),
    Announcements(AnnouncementsView),
    TodayAgenda(TodayAgenda),
    TimetableWeeks(Vec<TimetablePage>),
    AssignmentBoard(AssignmentBoard),
    CourseDetail(CourseDetail),
    AssignmentDetail(Option<AssignmentDetail>),
    CourseContent(Option<CourseContent>),
    ClassDays(Option<ClassDaysView>),
    CourseSearch(Option<CourseSearch>),
    NewEventDraft(NewEventDraft),
    EventDraft(EventDraft),
    ClassRoom(ClassRoom),
    EventCheck(EventCheck),
    CourseCheck(CourseCheck),
    ExamAssociation(ExamAssociation),
    LectureSearch(LectureSearch),
    LectureList(LectureList),
    DayAgenda(Vec<Occurrence>),
    CalendarState(#[cfg_attr(feature = "ts", ts(type = "unknown | null"))] Option<Value>),
    QuarterRange(Option<QuarterRange>),
    ScheduledCourses(#[cfg_attr(feature = "ts", ts(type = "unknown[]"))] Vec<Value>),
    ExamCourses(ExamCourseList),
    AcademicYear(AcademicYearCalendar),
    TimetableYear(TimetableYear),
    QuarterIcs(String),
    DeclaredCredits(Option<f64>),
    DisplayColor(String),
    IntensiveDays(Vec<ScheduleIntensiveDay>),
    AcademicProfile(#[cfg_attr(feature = "ts", ts(type = "unknown"))] Value),
    AcademicTerm(Option<String>),
    Glance(GlanceSnapshot),
    NotificationPlan(NotificationPlan),
    ClassGroups(Vec<ClassGroupChoice>),
    Records(#[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))] Value),
    Preferences(Preferences),
    SiteStyleSource(SiteStyleSource),
    StudyProfile(StudyProfileView),
}

impl WorkspaceQueryResult {
    /// The first moment this answer changes with time alone, with no commit:
    /// a course page's next exam ending, an open assignment's deadline. A
    /// shell keeps a held answer only until then.
    pub(crate) fn changes_at(&self) -> Option<DateTime<FixedOffset>> {
        match self {
            Self::CourseDetail(detail) => detail
                .exams
                .iter()
                .chain(&detail.exam_classes)
                .filter_map(|exam| exam.end_at().ok())
                .min(),
            Self::AssignmentDetail(Some(detail)) if detail.state == AssignmentState::Open => detail
                .deadline
                .as_ref()
                .and_then(|deadline| parse_timestamp(&deadline.at).ok()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ScheduleIntensiveDay {
    pub date: String,
    pub periods: [u8; 2],
}

/// `request` evaluated over `workspace` and the school records read with it.
pub fn query(
    workspace: &Value,
    school: &SchoolReads,
    request: WorkspaceQuery,
) -> Result<WorkspaceQueryResult, ScheduleError> {
    match request {
        WorkspaceQuery::LectureSearch { term, query } => {
            if let Some(term) = &term {
                Term::parse(term)?;
            }
            Ok(WorkspaceQueryResult::LectureSearch(search::lecture_search(
                workspace,
                school,
                term.as_deref(),
                &query,
            )))
        }
        WorkspaceQuery::ExamAssociation {
            exam_key,
            course_id,
        } => Ok(WorkspaceQueryResult::ExamAssociation(exam_association(
            workspace,
            school,
            &exam_key,
            course_id.as_deref(),
        )?)),
        WorkspaceQuery::TeachingPeriods => Ok(WorkspaceQueryResult::TeachingPeriods(
            teaching_periods(workspace)?,
        )),
        WorkspaceQuery::WorkspaceOverview { term } => Ok(WorkspaceQueryResult::WorkspaceOverview(
            workspace_overview(workspace, school, &term)?,
        )),
        WorkspaceQuery::SubscriptionViews => Ok(WorkspaceQueryResult::SubscriptionViews(
            crate::reference_refresh::subscription_views(workspace),
        )),
        WorkspaceQuery::PlanningWeek { term } => Ok(WorkspaceQueryResult::PlanningWeek(
            planning_week(workspace, &school.rooms, &term)?,
        )),
        WorkspaceQuery::AcademicYears {
            date,
            selected_year,
        } => {
            let current_year = calendar::academic_year_of(&date)?;
            let mut years = vec![current_year, selected_year];
            years.extend(
                array(workspace, "academicCalendar")
                    .iter()
                    .filter_map(|row| {
                        row.get("academicYear")
                            .and_then(Value::as_i64)
                            .map(|year| year as i32)
                            .or_else(|| {
                                text(row, "date")
                                    .and_then(|date| calendar::academic_year_of(date).ok())
                            })
                    }),
            );
            years.extend(array(workspace, "exceptions").iter().filter_map(|row| {
                text(row, "date").and_then(|date| calendar::academic_year_of(date).ok())
            }));
            years.sort_unstable();
            years.dedup();
            Ok(WorkspaceQueryResult::AcademicYears(AcademicYearIndex {
                current_year,
                years,
            }))
        }
        WorkspaceQuery::Announcements => Ok(WorkspaceQueryResult::Announcements(
            crate::announcements::view(
                &school.announcements,
                workspace,
                &school.dismissed_announcements,
                crate::clock::now(),
            ),
        )),
        WorkspaceQuery::Today { now } => Ok(WorkspaceQueryResult::Today(today_view(
            workspace,
            school,
            parse_timestamp(&now)?,
        )?)),
        WorkspaceQuery::TodayAgenda { date, now } => Ok(WorkspaceQueryResult::TodayAgenda(
            today_agenda::read(workspace, school, date.as_deref(), parse_timestamp(&now)?)?,
        )),
        WorkspaceQuery::TimetableWeeks { monday, reach } => {
            Ok(WorkspaceQueryResult::TimetableWeeks(
                range::timetable_weeks(workspace, school, &monday, reach)?,
            ))
        }
        WorkspaceQuery::AssignmentBoard { now, term } => {
            let term = term.map(|term| Term::parse(&term)).transpose()?;
            Ok(WorkspaceQueryResult::AssignmentBoard(assignment_board(
                workspace,
                parse_timestamp(&now)?,
                term.map(|term| term.to_string()),
            )?))
        }
        WorkspaceQuery::CourseDetail { course_id, now } => Ok(WorkspaceQueryResult::CourseDetail(
            course_detail(workspace, school, &course_id).without_ended(parse_timestamp(&now)?),
        )),
        WorkspaceQuery::CourseContent { course_id, now } => {
            Ok(WorkspaceQueryResult::CourseContent(course_content(
                workspace,
                school,
                &course_id,
                parse_timestamp(&now)?,
            )?))
        }
        WorkspaceQuery::ClassDays {
            course_id,
            now,
            draft,
            edit,
        } => Ok(WorkspaceQueryResult::ClassDays(course_content::class_days(
            workspace,
            school,
            &course_id,
            &draft,
            edit.as_ref(),
            parse_timestamp(&now)?,
        )?)),
        WorkspaceQuery::CourseSearch { course_id, query } => {
            Ok(WorkspaceQueryResult::CourseSearch(search::course_search(
                workspace, &course_id, &query,
            )?))
        }
        WorkspaceQuery::NewEventDraft {
            date,
            weekday,
            periods,
        } => Ok(WorkspaceQueryResult::NewEventDraft(
            event_draft::new_event_draft(workspace, &date, weekday, periods)?,
        )),
        WorkspaceQuery::EventDraft { id } => Ok(WorkspaceQueryResult::EventDraft(
            event_draft::event_draft(workspace, &id)?,
        )),
        WorkspaceQuery::ClassRoom { key } => Ok(WorkspaceQueryResult::ClassRoom(
            class_room::class_room(workspace, &school.rooms, &key)?,
        )),
        WorkspaceQuery::CourseCheck { meetings } => {
            Ok(WorkspaceQueryResult::CourseCheck(course_check(&meetings)))
        }
        WorkspaceQuery::EventCheck {
            title,
            days,
            start_time,
            end_time,
            color,
        } => Ok(WorkspaceQueryResult::EventCheck(EventCheck {
            problem: event_problem(&title, &days, &start_time, &end_time, color.as_deref()),
        })),
        WorkspaceQuery::AssignmentDetail { assignment_id } => {
            Ok(WorkspaceQueryResult::AssignmentDetail(assignment_detail(
                workspace,
                &assignment_id,
                crate::clock::now().fixed_offset(),
            )))
        }
        WorkspaceQuery::DeadlineDisplay { at, now } => Ok(WorkspaceQueryResult::DeadlineDisplay(
            deadline_view(parse_timestamp(&at)?, parse_timestamp(&now)?),
        )),
        WorkspaceQuery::TaskView { now } => Ok(WorkspaceQueryResult::TaskView(task_view(
            workspace,
            parse_timestamp(&now)?,
        )?)),
        WorkspaceQuery::LectureList { term, now } => Ok(WorkspaceQueryResult::LectureList(
            lecture_list::lecture_list(workspace, school, &term, parse_timestamp(&now)?)?,
        )),
        WorkspaceQuery::DayAgenda {
            term,
            date,
            options,
        } => {
            Term::parse(&term)?;
            parse_civil_date(&date)?;
            Ok(WorkspaceQueryResult::DayAgenda(resolve_day_agenda(
                workspace,
                school,
                &term,
                &date,
                AgendaOptions {
                    include_personal: options.include_personal.unwrap_or(true),
                    include_cancelled_courses: options.include_cancelled_courses,
                    courses: options.courses.map(Into::into),
                    events: options.events,
                },
            )?))
        }
        WorkspaceQuery::CalendarState { date } => {
            parse_civil_date(&date)?;
            Ok(WorkspaceQueryResult::CalendarState(
                calendar::calendar_state(workspace, &date),
            ))
        }
        WorkspaceQuery::QuarterRange { term } => {
            Term::parse(&term)?;
            Ok(WorkspaceQueryResult::QuarterRange(calendar::quarter_range(
                workspace, &term,
            )?))
        }
        WorkspaceQuery::ScheduledCourses { term } => {
            Term::parse(&term)?;
            Ok(WorkspaceQueryResult::ScheduledCourses(scheduled_courses(
                workspace, &term,
            )))
        }
        WorkspaceQuery::ExamCourses => Ok(WorkspaceQueryResult::ExamCourses(
            exam_courses::current(workspace, school)?,
        )),
        WorkspaceQuery::AcademicYear { year } => Ok(WorkspaceQueryResult::AcademicYear(
            academic_year_calendar(workspace, year)?,
        )),
        WorkspaceQuery::TimetableYear { year } => Ok(WorkspaceQueryResult::TimetableYear(
            calendar::timetable_year(workspace, year)?,
        )),
        WorkspaceQuery::QuarterIcs {
            term,
            scope,
            generated_at,
        } => {
            let now = parse_timestamp(&generated_at)?;
            Ok(WorkspaceQueryResult::QuarterIcs(export_quarter_ics(
                workspace, school, &term, scope, now,
            )?))
        }
        WorkspaceQuery::DeclaredCredits { term } => Ok(WorkspaceQueryResult::DeclaredCredits(
            declared_term_credits(array(workspace, "registrations"), &term)?,
        )),
        WorkspaceQuery::DisplayColor { course } => Ok(WorkspaceQueryResult::DisplayColor(
            display_color(&request_value(course)?),
        )),
        WorkspaceQuery::IntensiveDays { from, to, periods } => {
            let teaching_periods = teaching_periods(workspace)?;
            Ok(WorkspaceQueryResult::IntensiveDays(intensive_days(
                &teaching_periods,
                &from,
                &to,
                periods,
            )?))
        }
        WorkspaceQuery::ValidateAcademicProfile { profile } => {
            Ok(WorkspaceQueryResult::AcademicProfile(
                validate_academic_profile(&request_value(profile)?)?,
            ))
        }
        WorkspaceQuery::AcademicTermForDate { date, profile } => {
            Ok(WorkspaceQueryResult::AcademicTerm(academic_term_for_date(
                &date,
                &request_value(profile)?,
            )?))
        }
        WorkspaceQuery::Glance { now } => Ok(WorkspaceQueryResult::Glance(glance(
            workspace,
            school,
            parse_timestamp(&now)?,
        )?)),
        WorkspaceQuery::NotificationPlan {
            now,
            horizon,
            locale,
        } => Ok(WorkspaceQueryResult::NotificationPlan(notification_plan(
            workspace,
            school,
            parse_timestamp(&now)?,
            parse_timestamp(&horizon)?,
            locale,
        )?)),
        WorkspaceQuery::Preferences => Ok(WorkspaceQueryResult::Preferences(
            preferences::preferences(workspace)?,
        )),
        WorkspaceQuery::SiteStyleSource { site } => Ok(WorkspaceQueryResult::SiteStyleSource(
            preferences::site_style_source(workspace, site)?,
        )),
        WorkspaceQuery::StudyProfile => Ok(WorkspaceQueryResult::StudyProfile(
            preferences::study_profile(workspace)?,
        )),
        WorkspaceQuery::Records { fields } => {
            let mut records = serde_json::Map::new();
            for field in fields.iter().map(String::as_str).chain(ALWAYS_RECORDS) {
                if let Some(value) = workspace.get(field) {
                    records.insert(field.to_owned(), value.clone());
                }
            }
            records.insert(
                "reminderLeadOptions".into(),
                serde_json::json!(reminder_lead_options(
                    &workspace["settings"]["notifications"]
                )?),
            );
            Ok(WorkspaceQueryResult::Records(Value::Object(records)))
        }
        WorkspaceQuery::ClassGroups { today } => {
            parse_civil_date(&today)?;
            Ok(WorkspaceQueryResult::ClassGroups(class_group_choices(
                workspace, &today,
            )))
        }
    }
}

struct WorkspaceTerms {
    current: Term,
    selected: String,
    planning: String,
    shown: Term,
    available: Vec<String>,
}

fn workspace_terms(
    workspace: &Value,
    school: &SchoolReads,
    requested: &str,
    graded_terms: impl IntoIterator<Item = String>,
) -> Result<WorkspaceTerms, ScheduleError> {
    let current = text(workspace, "currentTerm")
        .or_else(|| (!requested.is_empty()).then_some(requested))
        .ok_or_else(|| ScheduleError::InvalidInput("Current term is unavailable.".into()))?;
    let current_term = Term::parse(current)?;
    let selected = text(workspace, "selectedTerm").unwrap_or(current);
    let mut available = exams::exam_terms(workspace, school);
    available.extend(graded_terms);
    available.extend(
        array(workspace, "terms")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned),
    );
    available.insert(current.to_owned());
    let planning = if available.contains(selected) {
        selected
    } else {
        current
    };
    let shown = if requested.is_empty() {
        planning
    } else {
        requested
    };
    Ok(WorkspaceTerms {
        current: current_term,
        selected: selected.into(),
        planning: planning.into(),
        shown: Term::parse(shown)?,
        available: available.into_iter().collect(),
    })
}

fn workspace_overview(
    workspace: &Value,
    school: &SchoolReads,
    term: &str,
) -> Result<WorkspaceOverview, ScheduleError> {
    let earned = credits::earned_credits_by_term(array(workspace, "grades"));
    let terms = workspace_terms(workspace, school, term, earned.keys().cloned())?;
    let term = terms.shown.to_string();
    let colors = array(workspace, "courses")
        .iter()
        .filter(|course| visible(course))
        .filter_map(|course| Some((text(course, "id")?.to_owned(), display_color(course))))
        .collect();
    let courses = scheduled_courses(workspace, &term);
    let term_course_ids = course_scope::lecture_courses(workspace, Some(&term))
        .into_iter()
        .filter_map(|course| text(course, "id").map(str::to_owned))
        .collect();
    let enrolled_course_ids: Vec<String> = array(workspace, "memberships")
        .iter()
        .filter(|row| visible(row) && text(row, "termId") == Some(term.as_str()))
        .filter_map(|row| text(row, "courseId").map(str::to_owned))
        .collect();
    let declared_credits = declared_term_credits(array(workspace, "registrations"), &term)?;
    let current = terms.current;
    let current_term = current.to_string();
    let selected = terms.shown;
    let current_semester =
        current.year == selected.year && (current.quarter - 1) / 2 == (selected.quarter - 1) / 2;
    let term_credits = if current_semester {
        declared_credits.or_else(|| earned.get(&term).copied())
    } else {
        earned.get(&term).copied().or(declared_credits)
    }
    .unwrap_or_else(|| {
        courses
            .iter()
            .filter_map(|course| course.get("credits").and_then(Value::as_f64))
            .sum()
    });
    let mut default_finder_keys = vec![if selected == current {
        "curr".into()
    } else {
        format!("{}Q", selected.quarter)
    }];
    let department_id = workspace
        .pointer("/settings/departmentId")
        .and_then(Value::as_str);
    if let Some(key) = department_id.and_then(crate::course_query::department_key) {
        default_finder_keys.push(key);
    }
    Ok(WorkspaceOverview {
        term: term.clone(),
        today_term: current_term.clone(),
        current_term,
        selected_term: terms.selected,
        courses_term: terms.planning,
        range: calendar::quarter_range(workspace, &term)?,
        courses,
        term_course_ids,
        declared_credits,
        term_credits,
        colors,
        enrolled_course_ids,
        placements: course_scope::placement_actions(workspace, &term),
        all_terms: terms.available,
        default_finder_keys,
    })
}

/// Fields every `Records` answer carries.
const ALWAYS_RECORDS: [&str; 6] = [
    "settings",
    "academicProfile",
    "deviceId",
    "selectedTerm",
    "currentTerm",
    "terms",
];

pub(crate) fn parse_timestamp(raw: &str) -> Result<DateTime<FixedOffset>, ScheduleError> {
    static RFC3339: std::sync::LazyLock<Result<regex::Regex, regex::Error>> =
        std::sync::LazyLock::new(|| {
            regex::Regex::new(
                r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$",
            )
        });
    let valid_shape = RFC3339
        .as_ref()
        .map_err(|error| ScheduleError::Compatibility(error.to_string()))?
        .is_match(raw);
    if !valid_shape {
        return Err(ScheduleError::InvalidInput(
            "timestamp must be RFC 3339".into(),
        ));
    }
    DateTime::parse_from_rfc3339(raw)
        .map_err(|_| ScheduleError::InvalidInput("timestamp must be RFC 3339".into()))
}

pub(crate) fn array<'a>(workspace: &'a Value, key: &str) -> &'a [Value] {
    workspace
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub(crate) fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// A string field, or "" when it is missing or not a string.
pub(crate) fn text_or_empty<'a>(value: &'a Value, key: &str) -> &'a str {
    text(value, key).unwrap_or_default()
}

/// Not tombstoned. Unlike [`visible`], a row the school no longer lists
/// still counts: course details keep cached rows until they are deleted.
pub(crate) fn not_deleted(row: &Value) -> bool {
    row.get("deletedAt").is_none_or(Value::is_null)
}

pub(crate) fn visible(value: &Value) -> bool {
    value.get("deletedAt").is_none_or(Value::is_null)
        && value.get("missingSince").is_none_or(Value::is_null)
}

/// A membership of a course the person takes: one they did not withdraw from.
pub(crate) fn enrolled(membership: &Value) -> bool {
    visible(membership) && text(membership, "status") != Some("withdrawn")
}

pub(crate) fn visible_by_id<'a>(workspace: &'a Value, table: &str, id: &str) -> Option<&'a Value> {
    array(workspace, table)
        .iter()
        .find(|row| visible(row) && text(row, "id") == Some(id))
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    vec![
        TeachingPeriod::decl(cfg),
        TimetableAxis::decl(cfg),
        timing::AxisStop::decl(cfg),
        timing::AxisRow::decl(cfg),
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
        NotificationLocale::decl(cfg),
        reminders::NotificationPriority::decl(cfg),
        NotificationItem::decl(cfg),
        NotificationPlan::decl(cfg),
        ReminderLeadOptions::decl(cfg),
        Preferences::decl(cfg),
        NotificationChoices::decl(cfg),
        Preference::decl(cfg),
        preferences::SiteStyle::decl(cfg),
        preferences::SiteStyleSource::decl(cfg),
        StudyProfileView::decl(cfg),
        reminders::AssignmentLeadOptions::decl(cfg),
        GlanceSnapshot::decl(cfg),
        AgendaRequestOptions::decl(cfg),
        DatedAgenda::decl(cfg),
        occurrence::PlanningDay::decl(cfg),
        occurrence::CourseConflict::decl(cfg),
        PlanningWeek::decl(cfg),
        occurrence::EventCarryOver::decl(cfg),
        ColorCourse::decl(cfg),
        requests::ColorOverrides::decl(cfg),
        CourseDetail::decl(cfg),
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
        <crate::course_materials::CourseKey as TS>::decl(cfg),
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
        TaskDeadlineView::decl(cfg),
        tasks::DeadlineState::decl(cfg),
        tasks::CountdownUnit::decl(cfg),
        tasks::CountdownComponent::decl(cfg),
        tasks::AssignmentGroups::decl(cfg),
        TaskView::decl(cfg),
        TodayPhase::decl(cfg),
        TodayClass::decl(cfg),
        today::DeadlineItem::decl(cfg),
        today::MaterialItem::decl(cfg),
        today::RecentItem::decl(cfg),
        RecentKind::decl(cfg),
        TodayView::decl(cfg),
        crate::announcements::AnnouncementSeverity::decl(cfg),
        crate::announcements::AnnouncementLink::decl(cfg),
        crate::announcements::AnnouncementView::decl(cfg),
        crate::announcements::AnnouncementsView::decl(cfg),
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
        WorkspaceQuery::decl(cfg),
        WorkspaceQueryResult::decl(cfg),
    ]
}

fn request_value(value: impl Serialize) -> Result<Value, ScheduleError> {
    serde_json::to_value(value).map_err(|error| ScheduleError::InvalidInput(error.to_string()))
}
