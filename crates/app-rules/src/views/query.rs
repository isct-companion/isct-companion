//! The queries a shell asks, what each reads, and the one place that answers
//! them.

use crate::announcements::{view, AnnouncementsView, RunningApp};
use crate::error::RuleError;
use crate::freshness::reference::{subscription_views, SubscriptionViews};
use crate::schedule::alternation::{class_group_choices, ClassGroupChoice};
use crate::schedule::calendar::{academic_year_calendar, AcademicYearCalendar, TimetableYear};
use crate::schedule::class_room::ClassRoom;
use crate::schedule::exams::{exam_association, ExamAssociation};
use crate::schedule::lesson_plan::{ClassDayDraft, ClassDayEdit};
use crate::schedule::occurrence::{
    intensive_days, planning_week, scheduled_courses, PlanningWeek, ScheduleIntensiveDay,
    SessionReview,
};
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::{
    deadline_view, task_view, AssignmentState, TaskDeadlineView, TaskView,
};
use crate::schedule::{calendar, class_room};
use crate::school::site::SchoolSite;
use crate::views::assignment_board::{assignment_board, AssignmentBoard};
use crate::views::course_content::{course_content, ClassDaysView, CourseContent};
use crate::views::course_detail::{
    assignment_detail, course_detail, AssignmentDetail, CourseDetail,
};
use crate::views::event_form::{event_draft, new_event_draft, EventDraft, NewEventDraft};
use crate::views::exam_courses::ExamCourseList;
use crate::views::ics::{export_quarter_ics, CalendarExportScope};
use crate::views::lecture_list::LectureList;
use crate::views::overview::{workspace_overview, AcademicYearIndex, WorkspaceOverview};
use crate::views::preferences::{Preferences, SiteStyleSource, StudyProfileView};
use crate::views::search::{CourseSearch, LectureSearch};
use crate::views::timetable::TimetablePage;
use crate::views::today::{today_view, TodayView};
use crate::views::today_agenda::TodayAgenda;
use crate::views::{
    course_content, exam_courses, lecture_list, preferences, search, timetable, today_agenda,
};
use crate::workspace::academic_profile::validate_academic_profile;
use crate::workspace::changes::WorkspaceChange::*;
use crate::workspace::changes::{feeding, loadable, WorkspaceChange};
use crate::workspace::checks::{course_check, event_problem, CourseCheck, EventCheck};
use crate::workspace::contracts::{AcademicCalendarDay, AcademicProfile, Workspace};
use crate::workspace::dates::{parse_civil_date, parse_timestamp, Term};
use crate::workspace::notifications::reminder_lead_options;
use crate::workspace::periods::{teaching_periods, TeachingPeriod};
use crate::workspace::rows::{self, shell_json, Stored};
use crate::workspace::versions::canonical_numbers;
use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorkspaceQuery {
    /// The alerts to show: the project's, and this device's closed ones left out.
    Announcements,
    /// The clock of each teaching period, the person's own where they set one.
    TeachingPeriods,
    /// The terms, the term to show and its courses with credits and colours. An
    /// empty `term` is the one the app opens on.
    WorkspaceOverview { term: String },
    /// The published data this device follows and the state of each.
    SubscriptionViews,
    /// A term's timetable as a template: its courses and weekly events by weekday,
    /// with the classes that clash.
    PlanningWeek { term: String },
    /// The academic years there is calendar data for, with the current one and
    /// `selectedYear`.
    AcademicYears { date: String, selected_year: i32 },
    /// Every assignment grouped by when it is due, by term and for Today, with each
    /// one's state and deadline.
    TaskView { now: String },
    /// Today: phase, hero and sections for this moment.
    Today { now: String },
    /// The selected date's agenda, with the surrounding week for navigation.
    TodayAgenda { date: Option<String>, now: String },
    /// Timetable weeks and their axes: classes, exams and personal events,
    /// Monday to Friday and the weekend days each week reaches. Reach counts
    /// weeks on either side.
    TimetableWeeks { monday: String, reach: u8 },
    /// Phone assignment lists. Without a term the archive covers every quarter.
    AssignmentBoard {
        now: String,
        #[serde(default)]
        term: Option<String>,
    },
    /// A course's page. Exams over at `now` are left out.
    CourseDetail { course_id: String, now: String },
    /// A course's LMS content lesson by lesson.
    CourseContent { course_id: String, now: String },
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
    CourseSearch { course_id: String, query: String },
    /// How long until, or since, the deadline `at`, as the app words it.
    DeadlineDisplay { at: String, now: String },
    /// One assignment with its LMS text and files, for an in-app page.
    AssignmentDetail { assignment_id: String },
    /// The courses an exam can be linked to, and the other exams `courseId` has.
    ExamAssociation {
        exam_key: String,
        course_id: Option<String>,
    },
    /// The courses, assignments, materials and exams `query` finds, in one term or
    /// in all.
    LectureSearch { term: Option<String>, query: String },
    /// A term's courses with the next class of each, and its exams.
    LectureList { term: String, now: String },
    /// The courses on a term's timetable.
    ScheduledCourses { term: String },
    /// This quarter's enrolled courses, for opening their past exams.
    ExamCourses,
    /// An academic year's calendar: its quarters, marked days and important dates.
    AcademicYear { year: i32 },
    /// Every week of an academic year with its quarter, for the timetable's
    /// time picker.
    TimetableYear { year: i32 },
    /// A quarter's classes, and weekly events when `scope` says so, as an iCalendar
    /// file.
    QuarterIcs {
        term: String,
        #[serde(default)]
        scope: CalendarExportScope,
        generated_at: String,
    },
    /// The dates from `from` to `to` with the clock of `periods`, for an intensive
    /// course.
    IntensiveDays {
        from: String,
        to: String,
        periods: [u8; 2],
    },
    /// Whether an academic profile can be saved, as saving judges it.
    ValidateAcademicProfile {
        #[cfg_attr(feature = "operations", schemars(with = "Value"))]
        profile: crate::workspace::contracts::AcademicProfile,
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
    EventDraft { id: String },
    /// The form for the room of the class session `key` (`Occurrence::key`)
    /// names, offered where `Occurrence::room_editable` is set.
    ClassRoom { key: String },
    /// The person's changes to class sessions that wait for them
    /// (`SessionReview`), settled with `WorkspaceIntent::DecideSession`.
    SessionReviews,
    /// Whether a course's meetings can be saved, as saving judges them.
    CourseCheck {
        #[cfg_attr(feature = "operations", schemars(with = "Value"))]
        meetings: Vec<crate::workspace::contracts::Meeting>,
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
    /// Semesters with 物理学演習・実験 and the red/white group of each.
    ClassGroups { today: String },
    /// Workspace records as stored, without deleted ones, only the fields named (e.g. `settings`,
    /// `plans`), for a page that edits them; settings, terms and the current
    /// term come with every answer.
    Records { fields: Vec<String> },
    /// The settings a phone shows, typed.
    Preferences,
    /// The CSS and script a school site's pages take, for the desktop's
    /// editor; the phones only switch and reset them.
    SiteStyleSource { site: SchoolSite },
    /// The study history the phones' study-profile screen edits.
    StudyProfile,
}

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

impl WorkspaceQuery {
    /// The changes whose records this query's result is computed from. A
    /// shell keeps the result until a `workspace-changed` names one of them;
    /// a query of only its own input reads none.
    pub fn reads(&self) -> Vec<WorkspaceChange> {
        if let Self::Records { fields } = self {
            let mut named = fields.clone();
            named.extend(ALWAYS_RECORDS.map(str::to_owned));
            return feeding(&named);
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
            Self::EventCheck { .. }
            | Self::CourseCheck { .. }
            | Self::ValidateAcademicProfile { .. } => &[],
            Self::EventDraft { .. } => &[Events],
            Self::TeachingPeriods
            | Self::NewEventDraft { .. }
            | Self::IntensiveDays { .. }
            | Self::AcademicYears { .. }
            | Self::AcademicYear { .. }
            | Self::TimetableYear { .. } => CALENDAR,
            Self::SubscriptionViews => &[Subscriptions, Freshness, Settings],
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
            | Self::SessionReviews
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
            | Self::CourseSearch { .. } => &[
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
        }
    }
}

/// The workspace fields `queries` are computed from (`DataStore::view`). A
/// `Records` answer copies only the fields it names, besides those every
/// view carries, so it loads only those: a page asking for its settings or
/// its scheduled tasks does not merge every course again. Every other query
/// loads what its reads feed (`workspace::changes::loaded_fields`). What an
/// answer reads, and so when it is read again, is `WorkspaceQuery::reads`
/// either way.
pub fn loaded_fields(queries: &[WorkspaceQuery]) -> std::collections::BTreeSet<&'static str> {
    let mut loaded = std::collections::BTreeSet::new();
    for query in queries {
        match query {
            WorkspaceQuery::Records { fields } => {
                loaded.extend(fields.iter().filter_map(|field| loadable(field)))
            }
            query => loaded.extend(crate::workspace::changes::loaded_fields(query.reads())),
        }
    }
    loaded
}

/// The union of what `queries` read, sorted, for a page that caches them
/// together.
pub fn reads_of<'a>(queries: impl IntoIterator<Item = &'a WorkspaceQuery>) -> Vec<WorkspaceChange> {
    let mut reads: Vec<_> = queries
        .into_iter()
        .flat_map(WorkspaceQuery::reads)
        .collect();
    reads.sort();
    reads.dedup();
    reads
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
    SubscriptionViews(#[cfg_attr(feature = "ts", ts(type = "unknown"))] SubscriptionViews),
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
    SessionReviews(Vec<SessionReview>),
    EventCheck(EventCheck),
    CourseCheck(CourseCheck),
    ExamAssociation(ExamAssociation),
    LectureSearch(LectureSearch),
    LectureList(LectureList),
    ScheduledCourses(Vec<crate::workspace::contracts::Course>),
    ExamCourses(ExamCourseList),
    AcademicYear(AcademicYearCalendar),
    TimetableYear(TimetableYear),
    QuarterIcs(String),
    IntensiveDays(Vec<ScheduleIntensiveDay>),
    AcademicProfile(#[cfg_attr(feature = "ts", ts(type = "unknown"))] AcademicProfile),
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
    pub fn changes_at(&self) -> Option<DateTime<FixedOffset>> {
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

/// `request` evaluated over `workspace` and the school records read with it, at
/// `now` in `app`. A request that names its own moment is answered for that.
pub fn query(
    workspace: &Workspace,
    school: &SchoolReads,
    request: WorkspaceQuery,
    now: DateTime<Utc>,
    app: RunningApp,
) -> Result<WorkspaceQueryResult, RuleError> {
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
        WorkspaceQuery::ExamAssociation { exam_key, course_id } => {
            Ok(WorkspaceQueryResult::ExamAssociation(exam_association(
                workspace,
                school,
                &exam_key,
                course_id.as_deref(),
            )?))
        }
        WorkspaceQuery::TeachingPeriods => {
            Ok(WorkspaceQueryResult::TeachingPeriods(teaching_periods(workspace)?))
        }
        WorkspaceQuery::WorkspaceOverview { term } => Ok(WorkspaceQueryResult::WorkspaceOverview(
            workspace_overview(workspace, school, &term)?,
        )),
        WorkspaceQuery::SubscriptionViews => Ok(WorkspaceQueryResult::SubscriptionViews(
            subscription_views(workspace, &school.freshness),
        )),
        WorkspaceQuery::PlanningWeek { term } => Ok(WorkspaceQueryResult::PlanningWeek(
            planning_week(workspace, &school.rooms, &term)?,
        )),
        WorkspaceQuery::AcademicYears { date, selected_year } => {
            let current_year = calendar::academic_year_of(&date)?;
            let mut years = vec![current_year, selected_year];
            let published = workspace.academic_calendar.iter();
            years.extend(published.filter_map(AcademicCalendarDay::year));
            let own = workspace.exceptions.iter();
            years.extend(own.filter_map(|day| calendar::academic_year_of(&day.date).ok()));
            // A year with the person's own quarter starts stays reachable
            // even when no official calendar covers it.
            let configured = workspace.academic_profile.years.iter();
            years.extend(configured.map(|year| year.academic_year));
            years.sort_unstable();
            years.dedup();
            Ok(WorkspaceQueryResult::AcademicYears(AcademicYearIndex { current_year, years }))
        }
        WorkspaceQuery::Announcements => Ok(WorkspaceQueryResult::Announcements(view(
            &school.announcements,
            &workspace.settings.locale,
            &school.dismissed_announcements,
            now,
            app,
        ))),
        WorkspaceQuery::Today { now } => Ok(WorkspaceQueryResult::Today(today_view(
            workspace,
            school,
            parse_timestamp(&now)?,
        )?)),
        WorkspaceQuery::TodayAgenda { date, now } => Ok(WorkspaceQueryResult::TodayAgenda(
            today_agenda::read(workspace, school, date.as_deref(), parse_timestamp(&now)?)?,
        )),
        WorkspaceQuery::TimetableWeeks { monday, reach } => {
            Ok(WorkspaceQueryResult::TimetableWeeks(timetable::timetable_weeks(
                workspace, school, &monday, reach,
            )?))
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
        WorkspaceQuery::ClassDays { course_id, now, draft, edit } => {
            Ok(WorkspaceQueryResult::ClassDays(course_content::class_days(
                workspace,
                school,
                &course_id,
                &draft,
                edit.as_ref(),
                parse_timestamp(&now)?,
            )?))
        }
        WorkspaceQuery::CourseSearch { course_id, query } => {
            Ok(WorkspaceQueryResult::CourseSearch(search::course_search(
                workspace, &course_id, &query,
            )?))
        }
        WorkspaceQuery::NewEventDraft { date, weekday, periods } => {
            Ok(WorkspaceQueryResult::NewEventDraft(new_event_draft(
                workspace, &date, weekday, periods,
            )?))
        }
        WorkspaceQuery::EventDraft { id } => {
            Ok(WorkspaceQueryResult::EventDraft(event_draft(workspace, &id)?))
        }
        WorkspaceQuery::ClassRoom { key } => Ok(WorkspaceQueryResult::ClassRoom(
            class_room::class_room(workspace, &school.rooms, &key)?,
        )),
        WorkspaceQuery::SessionReviews => Ok(WorkspaceQueryResult::SessionReviews(
            crate::schedule::occurrence::session_reviews(workspace, school)?,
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
                now.fixed_offset(),
            )))
        }
        WorkspaceQuery::DeadlineDisplay { at, now } => Ok(WorkspaceQueryResult::DeadlineDisplay(
            deadline_view(parse_timestamp(&at)?, parse_timestamp(&now)?),
        )),
        WorkspaceQuery::TaskView { now } => {
            Ok(WorkspaceQueryResult::TaskView(task_view(workspace, parse_timestamp(&now)?)?))
        }
        WorkspaceQuery::LectureList { term, now } => Ok(WorkspaceQueryResult::LectureList(
            lecture_list::lecture_list(workspace, school, &term, parse_timestamp(&now)?)?,
        )),
        WorkspaceQuery::ScheduledCourses { term } => {
            Term::parse(&term)?;
            Ok(WorkspaceQueryResult::ScheduledCourses(scheduled_courses(workspace, &term)))
        }
        WorkspaceQuery::ExamCourses => {
            Ok(WorkspaceQueryResult::ExamCourses(exam_courses::current(workspace, school)?))
        }
        WorkspaceQuery::AcademicYear { year } => {
            Ok(WorkspaceQueryResult::AcademicYear(academic_year_calendar(workspace, year)?))
        }
        WorkspaceQuery::TimetableYear { year } => {
            Ok(WorkspaceQueryResult::TimetableYear(calendar::timetable_year(workspace, year)?))
        }
        WorkspaceQuery::QuarterIcs { term, scope, generated_at } => {
            let now = parse_timestamp(&generated_at)?;
            Ok(WorkspaceQueryResult::QuarterIcs(export_quarter_ics(
                workspace, school, &term, scope, now,
            )?))
        }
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
            Ok(WorkspaceQueryResult::AcademicProfile(validate_academic_profile(&profile)?))
        }
        WorkspaceQuery::Preferences => {
            Ok(WorkspaceQueryResult::Preferences(preferences::preferences(workspace)))
        }
        WorkspaceQuery::SiteStyleSource { site } => Ok(WorkspaceQueryResult::SiteStyleSource(
            preferences::site_style_source(workspace, site)?,
        )),
        WorkspaceQuery::StudyProfile => {
            Ok(WorkspaceQueryResult::StudyProfile(preferences::study_profile(workspace)))
        }
        WorkspaceQuery::Records { fields } => {
            let mut records = serde_json::Map::new();
            for field in fields.iter().map(String::as_str).chain(ALWAYS_RECORDS) {
                if let Some(shown) = record_field(workspace, school, field)? {
                    records.insert(field.to_owned(), shown);
                }
            }
            let leads = reminder_lead_options(&workspace.settings.notifications);
            records.insert("reminderLeadOptions".into(), serde_json::to_value(leads)?);
            Ok(WorkspaceQueryResult::Records(Value::Object(records)))
        }
        WorkspaceQuery::ClassGroups { today } => {
            parse_civil_date(&today)?;
            Ok(WorkspaceQueryResult::ClassGroups(class_group_choices(workspace, &today)))
        }
    }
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

/// The field `name` of a `Records` answer, none for one there is not. Core
/// computes with deleted rows; no page shows one.
fn record_field(
    workspace: &Workspace,
    school: &SchoolReads,
    name: &str,
) -> Result<Option<Value>, RuleError> {
    fn shown<T: Stored + Serialize>(rows: &[T]) -> Result<Value, RuleError> {
        rows::visible(rows).map(shell_json).collect()
    }
    /// The school's records, whose fields without a value are `null`.
    fn listed<T: Stored + Serialize>(rows: &[T]) -> Result<Value, RuleError> {
        let mut rows = serde_json::to_value(rows::visible(rows).collect::<Vec<_>>())?;
        canonical_numbers(&mut rows);
        Ok(rows)
    }
    Ok(Some(match name {
        "schemaVersion" => workspace.schema_version.into(),
        "deviceId" => workspace.device_id.as_str().into(),
        "selectedTerm" => workspace.selected_term.as_str().into(),
        "currentTerm" => workspace.current_term.as_str().into(),
        "terms" => serde_json::to_value(workspace.terms.iter().flatten().collect::<Vec<_>>())?,
        "settings" => shell_json(&workspace.settings)?,
        "academicProfile" => shell_json(&workspace.academic_profile)?,
        "importStatus" => shell_json(&workspace.import_status)?,
        "syncStatus" => shell_json(&workspace.sync_status)?,
        "classGroups" => return workspace.class_groups.as_ref().map(shell_json).transpose(),
        "recentSeen" => return workspace.recent_seen.as_ref().map(shell_json).transpose(),
        "logs" => return workspace.logs.as_ref().map(shell_json).transpose(),
        "courses" => shown(&workspace.courses)?,
        "memberships" => shown(&workspace.memberships)?,
        "assignments" => shown(&workspace.assignments)?,
        "materials" => shown(&workspace.materials)?,
        "events" => shown(&workspace.events)?,
        "planItems" => shown(&workspace.plan_items)?,
        "exceptions" => shown(&workspace.exceptions)?,
        "intensiveSchedules" => shown(&workspace.intensive_schedules)?,
        "academicCalendar" => shown(&workspace.academic_calendar)?,
        "gpaSummary" => shown(&workspace.gpa_summary)?,
        "departments" => shown(&workspace.departments)?,
        "recommendedCourses" => shown(&workspace.recommended_courses)?,
        "importantDates" => shown(&workspace.important_dates)?,
        "classSchedules" => shown(&workspace.class_schedules)?,
        "scheduleOverrides" => shown(&workspace.schedule_overrides)?,
        "sessionRecords" => shown(&workspace.session_records)?,
        "subscriptions" => shown(&workspace.subscriptions)?,
        "scheduledTasks" => shown(&workspace.scheduled_tasks)?,
        "registrations" => listed(&workspace.registrations)?,
        "grades" => listed(&workspace.grades)?,
        "lmsCourses" => listed(&workspace.lms_courses)?,
        "freshness" => serde_json::to_value(&school.freshness.freshness)?,
        "pageAvailability" => serde_json::to_value(&school.freshness.page_availability)?,
        _ => return Ok(None),
    }))
}
