//! The workspace and its records: what the store reads of its tables, every
//! rule computes with and the shells receive.
use crate::error::RuleError;
use crate::school::lms::{ForumPost, Submission};
use crate::text::locale::Localized;
use crate::workspace::class_groups::ClassGroup;
use crate::workspace::dates::parse_civil_date;
use crate::workspace::fields::FieldTimes;
use crate::workspace::or_newer::{Named, OrNewer};
use crate::workspace::periods::{validate_period_range, TeachingPeriod};
use crate::workspace::school_records::{Grade, LmsCourseRecord, Registration};
use crate::workspace::session_mark::SessionMark;
use crate::workspace::study_profile::StudyEnrollment;
use serde::{Deserialize, Serialize};
use serde_json::Value;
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
named!(
    /// What the course is to the student in that quarter.
    MembershipStatus {
        /// The person put it on the timetable.
        Declared = "declared",
        Registered = "registered",
        LmsMember = "lms-member",
        Completed = "completed",
        Withdrawn = "withdrawn",
    }
);
named!(
    PlanState {
        Candidate = "candidate",
        Planned = "planned",
    }
);
named!(
    /// What a day the person set apart is.
    ExceptionType {
        NoClass = "no-class",
        Holiday = "holiday",
        Break = "break",
        /// Another weekday's classes meet.
        Replacement = "replacement",
    }
);
named!(
    /// What a stored change is of: a class session, or an exam of the timetable.
    TargetKind {
        Course = "course",
        Exam = "exam",
    }
);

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum InstructionLanguage {
    Ja,
    En,
    JaEn,
    Other,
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

contract!(#[derive(Default)] CreditSplit { pub lecture: f64, pub exercise: f64, pub lab: f64, });
contract!(Meeting {
    pub days: Vec<u8>, pub periods: Vec<u8>, pub start_time: String, pub end_time: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub term_ids: Option<Vec<String>>,
    pub room: String,
    /// The school's room where `room` is the person's (read model only).
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub school_room: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub valid_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub valid_to: Option<String>,
});
contract!(#[derive(Default)] CourseNames { pub title: Localized, pub instructor: Localized, });
// Which LMS section (lesson) one class meeting covered, as the person marked it.
contract!(LessonMark { pub occurrence: String, #[cfg_attr(feature = "ts", ts(type = "number"))] pub section_id: u64 });
// The person's room for one weekly slot of a school course (`schedule::class_room`).
contract!(MeetingRoomOverride {
    /// The quarter, weekday and periods: `2026-3Q:1:5-6`.
    pub slot: String,
    pub room: String,
    /// The school's room when the person set theirs.
    pub base: String,
});
contract!(#[derive(Default)] CourseOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub instructor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub lesson_log: Option<Vec<LessonMark>>,
    /// Class dates the person added (`AddClassDate`), `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub extra_classes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub rooms: Option<Vec<MeetingRoomOverride>>,
});

contract!(Course {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[cfg_attr(feature = "ts", ts(type = "\"course\""))] pub kind: String,
    #[cfg_attr(feature = "ts", ts(type = "`${number}-${Quarter}`"))] pub term_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub offering_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub names: Option<CourseNames>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub lms_course_id: Option<u64>,
    pub code: String, pub title: String, pub instructor: String, pub credits: f64,
    pub credit_split: CreditSplit, pub instruction_language: InstructionLanguage,
    pub color: String, pub meetings: Vec<Meeting>, pub source: SourceRef,
    // The person's edits, which views fill in from `course_overrides`.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub overrides: Option<CourseOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});

contract!(Membership {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[cfg_attr(feature = "ts", ts(type = "\"membership\""))] pub kind: String,
    #[cfg_attr(feature = "ts", ts(type = "`${number}-${Quarter}`"))] pub term_id: String,
    pub course_id: String,
    #[cfg_attr(feature = "ts", ts(type = "\"declared\" | \"registered\" | \"lms-member\" | \"completed\" | \"withdrawn\""))] pub status: OrNewer<MembershipStatus>,
    pub evidence: SourceRef,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});

contract!(Assignment {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[cfg_attr(feature = "ts", ts(type = "\"assignment\""))] pub kind: String, pub course_id: String, pub title: String, pub details: String,
    pub due_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub lms_cmid: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub lms_course_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "\"unknown\" | \"open\" | \"submitted\" | \"graded\""))] pub submission: Option<Submission>,
    /// The grade as displayed by the LMS.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub grade: Option<String>,
    /// When a read of the LMS first found the grade.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub graded_at: Option<String>,
    /// Whether a read of the assignment's state has landed: a later one
    /// compares the grade.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub state_read: Option<bool>,
    /// Whether the LMS still takes work after the deadline, once it said so.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub accepts_submission: Option<bool>,
    /// Whether the assignment is handed in as files, once its settings said so.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub takes_files: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "\"unknown\" | \"draft\" | \"submitted\" | \"late\" | \"not-submitted\""))] pub submission_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub completed_at: Option<String>,
    pub source: SourceRef,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});

// What the LMS's reader gives as `null` when there is nothing is written as
// `null`; what it leaves out is left out.
//
// One file of an LMS folder, as its folder page lists it.
contract!(FolderFile { pub name: String, pub url: String });

contract!(Material {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[cfg_attr(feature = "ts", ts(type = "\"material\""))] pub kind: String, pub course_id: String, pub session: i32, pub title: String,
    #[serde(rename = "type")] #[cfg_attr(feature = "ts", ts(type = "\"pdf\" | \"link\" | \"video\""))] pub material_type: String,
    /// The module's name as the LMS gives it; `title` is what is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub cmid: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub lms_course_id: Option<u64>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub section_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub section_number: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub section_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub module: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub visible: Option<bool>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub body_html: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub resource_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub forum_posts: Option<Vec<ForumPost>>,
    /// A folder's files, kept from its last successful read.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub folder_files: Option<Vec<FolderFile>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub url: Option<String>,
    /// The time of its newest file, in Unix seconds, when the LMS gives one.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub modified: Option<i64>,
    /// When a read of the LMS first saw it in a course read before.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub new_at: Option<String>,
    pub source: SourceRef,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});

contract!(PersonalEvent {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[cfg_attr(feature = "ts", ts(type = "\"event\""))] pub kind: String,
    #[cfg_attr(feature = "ts", ts(type = "`${number}-${Quarter}`"))] pub term_id: String,
    pub title: String, pub room: String,
    /// 1 = Monday … 7 = Sunday; the event repeats on these days every week
    /// of its quarter. A copy synced from an older app may hold a one-date
    /// event without days, which then never occurs.
    #[serde(default)] pub days: Vec<u8>,
    pub start_time: String, pub end_time: String,
    /// `#rrggbb`; Core gives a new event a palette colour when none is chosen.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub color: Option<String>,
});
contract!(PlanItem {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[cfg_attr(feature = "ts", ts(type = "\"plan-item\""))] pub kind: String,
    #[cfg_attr(feature = "ts", ts(type = "`${number}-${Quarter}`"))] pub term_id: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub offering_id: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub course_id: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "\"candidate\" | \"planned\""))] pub state: OrNewer<PlanState>,
});
contract!(CalendarException {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub date: String,
    #[serde(rename = "type")] #[cfg_attr(feature = "ts", ts(type = "\"no-class\" | \"replacement\" | \"break\""))] pub exception_type: OrNewer<ExceptionType>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub replacement_day: Option<u8>, pub label: String,
});

/// One line of an offering's schedule, as the syllabus prints it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ScheduleEntry {
    Weekly {
        day: u8,
        periods: (u8, u8),
        #[serde(default, skip_serializing_if = "Option::is_none")]
        room: Option<Localized>,
    },
    Intensive(UntimedEntry),
    Seminar(UntimedEntry),
    Internship(UntimedEntry),
    OnDemand(UntimedEntry),
    Tba(UntimedEntry),
    RegistrationOnly(UntimedEntry),
}

/// What the syllabus says of an arrangement that is not weekly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UntimedEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub periods: Option<(u8, u8)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Localized>,
    /// The arrangement in the syllabus' words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The class kinds of an offering, and how it is given (`face-to-face`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfferingFormat {
    pub kinds: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
}
contract!(ClassFormat { pub kinds: Vec<String>, });
/// An offering of the catalog. A field an earlier version did not store is
/// optional.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Offering {
    #[serde(flatten)]
    pub meta: SyncMeta,
    pub year: i32,
    pub quarters: Vec<Quarter>,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_code: Option<String>,
    /// The offering units that list it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<Vec<String>>,
    pub title: Localized,
    pub instructors: Vec<Localized>,
    pub instruction_language: InstructionLanguage,
    pub format: OfferingFormat,
    pub credits: CreditSplit,
    pub schedule: Vec<ScheduleEntry>,
    pub intensive: bool,
    pub syllabus_url: String,
    /// Whether the school has written its syllabus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syllabus_written: Option<bool>,
    /// The course file that lists it (`undergraduate-7`): none for an offering
    /// an earlier version read from 教務.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_since: Option<String>,
}

contract!(IntensiveDay { pub date: String, pub periods: Option<(u8, u8)>, });
contract!(IntensiveSchedule {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub course_id: String, pub from: String, pub to: String, pub periods: (u8, u8),
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub days: Option<Vec<IntensiveDay>>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub room: Option<String>,
});
// The published files a record was made from.
contract!(Provenance {
    pub source: Vec<PublishedSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub guide_pdf: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub data_url: Option<String>,
});
contract!(PublishedSource {
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub id: Option<String>,
    pub title: String, pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub landing_page_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub retrieved_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub sha256: Option<String>,
});
contract!(DateRange { pub start: String, pub end: String, });
contract!(AcademicCalendarDay {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub academic_year: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub quarter: Option<Quarter>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub teaching_ranges: Option<Vec<DateRange>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub exam_ranges: Option<Vec<DateRange>>,
    pub date: String, #[serde(rename = "type")] pub day_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub replacement_day: Option<u8>, pub label: Localized,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source: Option<SourceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});
contract!(GpaSummary {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub gpa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub gpt: Option<f64>,
    pub earned_credits: f64,
    /// The share of credits passed, in percent.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub pass_rate: Option<f64>,
    pub fetched_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source: Option<SourceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});
contract!(Department {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub admission_year: i32, pub name: Localized, pub syllabus_scope: String,
    pub unit_code: String, pub guide_pdf: String,
    /// The admission year again, as rows of either list name it.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub cohort_year: Option<i32>,
    /// The department's part of the guide as published.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub recommended: Option<Vec<GuideCourse>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source: Option<SourceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});
// A course a department's study guide lists.
contract!(GuideCourse {
    pub category: Localized, pub level: i32,
    /// The code the department's table prints.
    pub code: String,
    /// Other codes the same subject is printed under.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub code_alias: Option<Vec<String>>,
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "\"required\" | \"recommended\""))] pub mark: Option<String>,
    pub title: Localized,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub credits: Option<CreditSplit>,
    #[serde(default)] pub competencies: Vec<u8>,
    #[serde(default)] pub content: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_pages: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_kind: Option<String>,
});
contract!(RecommendedCourse {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub admission_year: i32, pub department_id: String,
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub course: GuideCourse,
    /// The admission year again, as rows of either list name it.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub cohort_year: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub department_row_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source: Option<SourceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});
contract!(ImportantDate {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub academic_year: i32, pub start_date: String, pub end_date: String,
    pub label: Localized, pub category: String, pub source_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub label_english_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source: Option<SourceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});
// Dated sessions of an alternating course, published in Isct-Data.
contract!(ClassSession {
    pub date: String,
    #[cfg_attr(feature = "ts", ts(type = "\"orientation\" | \"exercise\" | \"lab\" | \"exam\" | \"no-class\""))] pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub group: Option<ClassGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub number: Option<String>,
});
contract!(ClassSchedule {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub academic_year: i32, pub course_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub class_label: Option<Localized>,
    pub offering_ids: Vec<String>, pub quarters: Vec<Quarter>, pub source_ids: Vec<String>,
    pub sessions: Vec<ClassSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source: Option<SourceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});
contract!(Exam {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    /// `class` marks a class row the exam timetable lists in the exam period.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"exam\" | \"class\""))] pub kind: Option<String>,
    pub academic_year: i32,
    #[cfg_attr(feature = "ts", ts(type = "\"undergraduate\" | \"graduate\""))] pub level: String,
    pub quarter: Quarter, pub course_code: String, pub date: String, pub label: Localized,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub course_id: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub class_label: Option<Localized>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub syllabus_course_id: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub periods: Option<(u8, u8)>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub start_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub end_time: Option<String>,
    pub room: Option<Localized>, pub rooms: Vec<Localized>,
    #[cfg_attr(feature = "ts", ts(type = "\"scheduled\" | \"cancelled\""))] pub status: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub notes: Option<Localized>,
    pub source_ids: Vec<String>, pub source_pages: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source: Option<SourceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});
contract!(ScheduleOverride {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub change: ScheduleChange,
});
// One record of the person's class-session changes (slotledger `ftq4h5`): its
// course, the lesson it changes and what of it. The values are the session
// rules' (`schedule::session_diff`), which read and check them.
contract!(SessionRecord {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub course_id: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))] pub target: Value,
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(skip))] pub change: SessionChange,
    // The lessons the conversion of the old format placed the record on.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(skip))] pub placed: Option<Vec<String>>,
    // When each field was written, which the session rules read.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(skip))] pub history: Option<FieldTimes>,
});
/// A session record's change by its fields, those of `session_diff::Delta`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nearby: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presence: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exam: Option<Value>,
}
// What the person changed about one class session or exam. Rules read this
// alone, so a change still being drafted reads like a stored one.
contract!(#[derive(Default)] ScheduleChange {
    pub target_key: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"course\" | \"exam\""))] pub target_kind: Option<OrNewer<TargetKind>>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub course_id: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub periods: Option<(u8, u8)>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub start_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub end_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub room: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub title: Option<String>,
    pub hidden: bool,
    /// The user's call on what this session is: an exam, a quiz (小テスト),
    /// a cancelled class (休講) or a class that runs. It outranks every
    /// published source.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"exam\" | \"quiz\" | \"cancelled\" | \"class\""))] pub mark: Option<OrNewer<SessionMark>>,
    /// On an exam correction: the published facts it was made against.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub base: Option<ExamBase>,
    /// On a session marked as an exam or quiz: where and when the exam
    /// takes place, kept apart from the class's own corrections above so
    /// removing the mark leaves the class as it was.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub exam: Option<SessionExam>,
});
contract!(SessionExam {
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub date: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub start_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub end_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub room: Option<String>,
});
// The published exam a correction was made against: its schedule then, to
// tell a later timetable change apart, and who the exam is, to follow it
// when the timetable renames its row or to show it when the row is gone.
contract!(ExamBase {
    pub date: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub start_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub end_time: Option<String>,
    pub room: String, pub term: String, pub code: String,
    #[cfg_attr(feature = "ts", ts(type = "\"exam\" | \"class\""))] pub kind: String,
    pub title: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub course_id: Option<String>,
});
impl ScheduleChange {
    /// The mark, where this version knows it.
    pub(crate) fn known_mark(&self) -> Option<SessionMark> {
        self.mark.as_ref()?.known()
    }

    /// Corrections must remain usable by agendas and notification planning.
    pub fn validate(&self) -> Result<(), RuleError> {
        self.periods
            .map(|(first, last)| validate_period_range([first, last]))
            .transpose()?;
        Self::validate_schedule(&self.date, &self.start_time, &self.end_time)?;
        self.exam.as_ref().map_or(Ok(()), |exam| {
            Self::validate_schedule(&exam.date, &exam.start_time, &exam.end_time)
        })
    }

    /// The day and times of a class session or an exam, and those an exam
    /// marked on a class keeps apart (`SessionExam`).
    fn validate_schedule(
        date: &Option<String>,
        start: &Option<String>,
        end: &Option<String>,
    ) -> Result<(), RuleError> {
        if let Some(date) = date {
            parse_civil_date(date)?;
        }
        for clock in [start, end].into_iter().flatten() {
            if chrono::NaiveTime::parse_from_str(clock, "%H:%M")
                .ok()
                .is_none_or(|value| value.format("%H:%M").to_string() != *clock)
            {
                return Err(RuleError::InvalidInput("Choose a valid time in HH:MM format.".into()));
            }
        }
        if start
            .as_ref()
            .zip(end.as_ref())
            .is_some_and(|(start, end)| start >= end)
        {
            return Err(RuleError::InvalidInput(
                "Exam end time must be after its start time.".into(),
            ));
        }
        Ok(())
    }
}
contract!(Subscription {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    /// Always `PUBLIC_INDEX` and never read; kept only because 1.4.2 rejects
    /// a synced row without it (slotledger n5v4q6).
    pub url: String,
    #[cfg_attr(feature = "ts", ts(type = "(typeof REFERENCE_KINDS)[number]"))] pub kind: String, pub enabled: bool,
});
// Nothing runs or shows these. The rows stay readable because stores and
// devices of earlier versions hold them.
contract!(ScheduledTask {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub name: String, #[cfg_attr(feature = "ts", ts(type = "\"school-refresh\" | \"lms-refresh\" | \"reference-refresh\" | \"export\" | \"hook\""))] pub action: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub hook_id: Option<String>, pub schedule: String, pub enabled: bool,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub last_occurrence_at: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub last_run_at: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub last_result: Option<String>,
});

contract!(AssignmentMark {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub source_key: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub assignment_id: Option<String>,
    pub hidden: bool,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub pinned: Option<bool>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub completed_at: Option<String>,
});
contract!(CourseOverride {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub source_key: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub course_id: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub title: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub instructor: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub color: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub lesson_log: Option<Vec<LessonMark>>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub extra_classes: Option<Vec<String>>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub rooms: Option<Vec<MeetingRoomOverride>>,
});

contract!(AgentAccess {
    pub enabled: bool,
    /// "Allow AI agents to write to LMS"; absent reads as off.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub lms_writes: Option<bool>,
});
contract!(Notifications {
    /// Resolved by Core (`workspace::notifications::resolve`); every field is
    /// present in the workspace a shell reads.
    pub classes: bool, pub assignments: bool,
    pub exams: bool,
    /// Quizzes count as exams on Today and in exam reminders.
    pub quizzes: bool,
    pub exam_lead_minutes: u32,
    pub class_lead_minutes: u32,
    pub assignment_lead_minutes: Vec<u32>,
    #[cfg_attr(feature = "ts", ts(type = "NotificationPermission"))] pub local_permission: String,
});
contract!(CloudSettings {
    #[cfg_attr(feature = "ts", ts(type = "\"none\" | \"google-drive\" | \"icloud\""))] pub provider: String,
    pub client_id: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub redirect_uri: Option<String>,
});
contract!(SubscriptionRefreshSettings {
    #[cfg_attr(feature = "ts", ts(type = "\"daily\""))] pub frequency: String,
    pub allow_cellular: bool,
});
contract!(SiteText {
    /// What the person saved in the place of the app's look for the site
    /// (`school_browser::presets`); empty keeps the app's.
    pub text: String,
    /// The app's own it was written from, which tells the person's changes
    /// from a later version of it.
    pub base: String,
});
contract!(SiteCustomization { pub css: SiteText, pub js: SiteText, });
contract!(SiteCustomizations {
    pub lms: SiteCustomization, pub kyomu: SiteCustomization, pub science_portal: SiteCustomization,
    pub tokyo_portal: SiteCustomization, pub tsubame: SiteCustomization, pub syllabus: SiteCustomization,
});
contract!(CustomizationHook { pub id: String, pub name: String, pub action: String, pub schedule: String, pub script: String, pub enabled: bool, });
contract!(Customization {
    pub background: String, pub sites: SiteCustomizations, pub hooks: Vec<CustomizationHook>,
});
contract!(SiteConsents {
    pub lms: bool, pub kyomu: bool, pub science_portal: bool,
    pub tokyo_portal: bool, pub tsubame: bool, pub syllabus: bool,
});
contract!(Settings {
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub department_id: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub lms_bilingual_filter: Option<bool>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub auto_download_limit_mb: Option<u32>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub auto_clean_days: Option<u32>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub agent_access: Option<AgentAccess>,
    #[cfg_attr(feature = "ts", ts(type = "\"system\" | \"light\" | \"dark\""))] pub appearance: String,
    /// The background theme: neutrals only; absent reads as `warm`.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"warm\" | \"cool\" | \"paper\" | \"mist\" | \"moss\""))] pub theme: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "\"comfortable\" | \"compact\""))] pub density: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"small\" | \"medium\" | \"large\""))] pub text_size: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub automatic_app_updates: Option<bool>,
    /// Whether this device looks for a newer version on its own and offers
    /// it; absent reads as on (`app_updates::update_checks`).
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub app_update_checks: Option<bool>,
    /// The release the person chose to skip: not offered again, a newer one is.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub skipped_app_version: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub restore_school_page: Option<bool>,
    /// What closing the desktop window does; absent reads as `ask`.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"ask\" | \"quit\" | \"background\""))] pub close_window: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub show_grades: Option<bool>,
    /// Whether this device connects the campus VPN when something uses the
    /// campus network (desktop only); absent reads as off.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub campus_vpn_on_demand: Option<bool>,
    /// Publisher sites this device sends through the campus VPN, for the
    /// papers the library subscribes to (desktop only); absent reads as
    /// `vpn::DEFAULT_PUBLISHERS`.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub campus_vpn_publishers: Option<Vec<String>>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub site_consents: Option<SiteConsents>,
    #[cfg_attr(feature = "ts", ts(type = "\"en\" | \"ja\" | \"zh\""))] pub locale: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"auto\" | \"ja\" | \"en\""))] pub content_language: Option<String>,
    /// Which maps app the campus map's "Open in Maps" links open in; absent
    /// reads as `apple`. Per device: what is installed differs.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"apple\" | \"google\""))] pub maps_app: Option<String>,
    /// How a room picked by name (a course's room, a search result) opens
    /// on the campus map: the flat floor or the building overview; absent
    /// reads as `flat`. Follows the user to every phone.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"flat\" | \"overview\""))] pub campus_map_room_view: Option<String>,
    pub notifications: Notifications, pub cloud: CloudSettings,
    pub subscription_refresh: SubscriptionRefreshSettings,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub customization: Option<Customization>,
    /// When the user acknowledged the one-time notice on data accuracy.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub data_notice_acknowledged_at: Option<String>,
    /// Whether this desktop has said once, on closing its window, that the
    /// app keeps running in the tray or the Dock.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub background_notice_shown: Option<bool>,
});
contract!(GradePathEntry { pub grade: String, pub academic_year: i32, });
contract!(QuarterStarts {
    #[serde(rename = "1Q")] #[cfg_attr(feature = "ts", ts(rename = "1Q"))] pub q1: String,
    #[serde(rename = "2Q")] #[cfg_attr(feature = "ts", ts(rename = "2Q"))] pub q2: String,
    #[serde(rename = "3Q")] #[cfg_attr(feature = "ts", ts(rename = "3Q"))] pub q3: String,
    #[serde(rename = "4Q")] #[cfg_attr(feature = "ts", ts(rename = "4Q"))] pub q4: String,
});
contract!(AcademicYearConfig { pub academic_year: i32, pub quarter_starts: QuarterStarts, });
contract!(AcademicProfile {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub admission_year: Option<i32>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "StudyEnrollment[]"))]
    pub study_enrollments: Option<Vec<StudyEnrollment>>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "TeachingPeriod[] | null"))]
    pub teaching_periods: Option<Vec<TeachingPeriod>>,
    pub grade_path: Vec<GradePathEntry>, pub years: Vec<AcademicYearConfig>,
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
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "Partial<Record<string, ClassGroup>>"))] pub class_groups: Option<std::collections::BTreeMap<String, ClassGroup>>,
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
    #[serde(default)] #[cfg_attr(feature = "ts", ts(skip))] pub recent_seen: Option<std::collections::BTreeMap<String, String>>,
});

contract!(IntegerPolicy { pub default: u32, pub min: u32, pub max: u32, });
contract!(CourseFilePolicy { pub auto_download_limit_mb: IntegerPolicy, pub retention_days: IntegerPolicy, });

pub fn course_file_policy() -> CourseFilePolicy {
    CourseFilePolicy {
        auto_download_limit_mb: IntegerPolicy { default: 20, min: 1, max: 1024 },
        retention_days: IntegerPolicy { default: 30, min: 1, max: 3650 },
    }
}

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
