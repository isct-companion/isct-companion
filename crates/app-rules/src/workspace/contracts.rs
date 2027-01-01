//! The workspace and its records: what the store reads of its tables, every
//! rule computes with and the shells receive.
use crate::workspace::class_groups::ClassGroup;
use crate::workspace::or_newer::{Named, OrNewer};
use crate::workspace::school_records::{Grade, LmsCourseRecord, Registration};
#[cfg(feature = "ts")]
use crate::{school::lms::ForumPost, text::locale::Localized};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[cfg(feature = "ts")]
use ts_rs::TS;

macro_rules! contract {
    ($(#[$extra:meta])* $name:ident { $($body:tt)* }) => {
        $(#[$extra])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(TS))]
        #[serde(rename_all = "camelCase")]
        pub struct $name { $($body)* }
    };
}

/// A fixed set of values, each stored under its name. The names are all that any
/// released version wrote; a synced record holds them as [`OrNewer`].
macro_rules! named {
    ($(#[$extra:meta])* $name:ident { $($(#[$about:meta])* $value:ident = $text:literal,)+ }) => {
        $(#[$extra])*
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$about])* #[serde(rename = $text)] $value,)+
        }

        impl Named for $name {
            fn name(self) -> &'static str {
                match self {
                    $(Self::$value => $text,)+
                }
            }
        }
    };
}

mod catalog;
mod changes;
mod courses;
mod coursework;
mod plans;
mod profile;
mod reference;
mod settings;

pub use catalog::*;
pub use changes::*;
pub use courses::*;
pub use coursework::*;
pub use plans::*;
pub use profile::*;
pub use reference::*;
pub use settings::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub enum Quarter {
    #[serde(rename = "1Q")]
    #[cfg_attr(feature = "ts", ts(rename = "1Q"))]
    Q1,
    #[serde(rename = "2Q")]
    #[cfg_attr(feature = "ts", ts(rename = "2Q"))]
    Q2,
    #[serde(rename = "3Q")]
    #[cfg_attr(feature = "ts", ts(rename = "3Q"))]
    Q3,
    #[serde(rename = "4Q")]
    #[cfg_attr(feature = "ts", ts(rename = "4Q"))]
    Q4,
}

impl Quarter {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Q1 => "1Q",
            Self::Q2 => "2Q",
            Self::Q3 => "3Q",
            Self::Q4 => "4Q",
        }
    }
}

contract!(#[derive(Default)] SyncMeta {
    /// Core's opaque form baseline, present on editable views only.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub edit_version: Option<String>,
    pub id: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))] pub rev: u64,
    pub updated_at: String,
    pub updated_by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub deleted_at: Option<String>,
});

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "kebab-case")]
pub enum SourceProvider {
    Sample,
    School,
    Lms,
    Kyomu,
    Manual,
    Import,
    Mcp,
    Subscription,
}

contract!(SourceRef {
    pub provider: SourceProvider,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub external_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub import_run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub fetched_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub hash: Option<String>,
});

contract!(ImportStatus {
    #[cfg_attr(feature = "ts", ts(type = "\"not-configured\" | \"connected\" | \"reconnect-required\" | \"error\""))] pub school: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub last_imported_at: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub message: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"fresh\" | \"cached\" | \"reconnect-required\" | \"error\""))] pub last_result: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub timetable_reviewed_at: Option<String>,
});

contract!(SyncStatus {
    #[cfg_attr(feature = "ts", ts(type = "\"idle\" | \"needs-configuration\" | \"syncing\" | \"error\""))] pub state: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub last_synced_at: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub message: Option<String>,
});

contract!(WorkspaceLog { pub at: String, pub source: String, pub phase: String, pub state: String, pub message: String, pub retryable: bool, });

contract!(Workspace {
    #[cfg_attr(feature = "ts", ts(type = "3"))] pub schema_version: u8, pub device_id: String,
    #[cfg_attr(feature = "ts", ts(type = "`${number}-${Quarter}`"))] pub selected_term: String,
    /// Derived by Rust from profile overrides, then the subscribed academic
    /// calendar. If neither has a usable boundary, the selected term is kept;
    /// no month-based academic-calendar assumptions are made here.
    #[cfg_attr(feature = "ts", ts(type = "`${number}-${Quarter}`"))] pub current_term: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "Array<`${number}-${Quarter}`>"))] pub terms: Option<Vec<String>>,
    pub courses: Vec<Course>, pub memberships: Vec<Membership>, pub assignments: Vec<Assignment>,
    pub materials: Vec<Material>, pub events: Vec<PersonalEvent>, pub plan_items: Vec<PlanItem>,
    pub exceptions: Vec<CalendarException>,
    pub intensive_schedules: Vec<IntensiveSchedule>,
    pub academic_calendar: Vec<AcademicCalendarDay>, pub gpa_summary: Vec<GpaSummary>,
    pub departments: Vec<Department>, pub recommended_courses: Vec<RecommendedCourse>,
    pub important_dates: Vec<ImportantDate>,
    pub class_schedules: Vec<ClassSchedule>,
    /// The red/white group chosen for each semester ("2026-3Q4Q") of
    /// alternating 物理学演習・実験 classes.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "Partial<Record<string, ClassGroup>>"))] pub class_groups: Option<BTreeMap<String, ClassGroup>>,
    pub schedule_overrides: Vec<ScheduleOverride>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SessionRecord>>", optional))] pub session_records: Vec<SessionRecord>,
    pub subscriptions: Vec<Subscription>, pub scheduled_tasks: Vec<ScheduledTask>,
    pub settings: Settings, pub academic_profile: AcademicProfile,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub logs: Option<Vec<WorkspaceLog>>,
    pub import_status: ImportStatus, pub sync_status: SyncStatus,
    // What no shell's type names, though a `Records` answer can carry it. Only
    // the views that ask for them have the school's records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] #[cfg_attr(feature = "ts", ts(skip))] pub registrations: Vec<Registration>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] #[cfg_attr(feature = "ts", ts(skip))] pub grades: Vec<Grade>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] #[cfg_attr(feature = "ts", ts(skip))] pub lms_courses: Vec<LmsCourseRecord>,
    /// The news of Today's recent items the person has seen, by item.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(skip))] pub recent_seen: Option<BTreeMap<String, String>>,
});

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "kebab-case")]
pub enum SchoolPageAvailabilityState {
    Available,
    Unavailable,
}

/// Latest authoritative capability observation for one school page, as the
/// store reads it from the page's `kyomu.page` freshness key.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SchoolPageAvailability {
    pub state: SchoolPageAvailabilityState,
    pub checked_at: String,
    pub message: String,
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    vec![
        Quarter::decl(cfg),
        InstructionLanguage::decl(cfg),
        Localized::decl(cfg),
        SyncMeta::decl(cfg),
        SourceProvider::decl(cfg),
        SourceRef::decl(cfg),
        CreditSplit::decl(cfg),
        Meeting::decl(cfg),
        CourseNames::decl(cfg),
        LessonMark::decl(cfg),
        MeetingRoomOverride::decl(cfg),
        CourseOverrides::decl(cfg),
        Course::decl(cfg),
        Membership::decl(cfg),
        Assignment::decl(cfg),
        ForumPost::decl(cfg),
        FolderFile::decl(cfg),
        Material::decl(cfg),
        PersonalEvent::decl(cfg),
        PlanItem::decl(cfg),
        CalendarException::decl(cfg),
        ClassFormat::decl(cfg),
        IntensiveDay::decl(cfg),
        IntensiveSchedule::decl(cfg),
        Provenance::decl(cfg),
        PublishedSource::decl(cfg),
        DateRange::decl(cfg),
        AcademicCalendarDay::decl(cfg),
        GpaSummary::decl(cfg),
        Department::decl(cfg),
        GuideCourse::decl(cfg),
        RecommendedCourse::decl(cfg),
        ImportantDate::decl(cfg),
        ClassSession::decl(cfg),
        ClassSchedule::decl(cfg),
        ScheduleOverride::decl(cfg),
        SessionRecord::decl(cfg),
        SessionExam::decl(cfg),
        ExamBase::decl(cfg),
        Subscription::decl(cfg),
        ScheduledTask::decl(cfg),
        AssignmentMark::decl(cfg),
        CourseOverride::decl(cfg),
        AgentAccess::decl(cfg),
        Notifications::decl(cfg),
        CloudSettings::decl(cfg),
        SubscriptionRefreshSettings::decl(cfg),
        SiteText::decl(cfg),
        SiteCustomization::decl(cfg),
        SiteCustomizations::decl(cfg),
        CustomizationHook::decl(cfg),
        Customization::decl(cfg),
        SiteConsents::decl(cfg),
        Settings::decl(cfg),
        GradePathEntry::decl(cfg),
        QuarterStarts::decl(cfg),
        AcademicYearConfig::decl(cfg),
        AcademicProfile::decl(cfg),
        ImportStatus::decl(cfg),
        SyncStatus::decl(cfg),
        WorkspaceLog::decl(cfg),
        Workspace::decl(cfg),
        IntegerPolicy::decl(cfg),
        CourseFilePolicy::decl(cfg),
    ]
}
