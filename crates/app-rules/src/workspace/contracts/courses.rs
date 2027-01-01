//! A course and what places it: its meetings, the person's edits of it, and the
//! quarters it is taken in.
use super::{Named, OrNewer, SourceRef, SyncMeta};
use crate::text::locale::Localized;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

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

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum InstructionLanguage {
    Ja,
    En,
    JaEn,
    Other,
}

impl Named for InstructionLanguage {
    fn name(self) -> &'static str {
        self.as_str()
    }
}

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
    pub credit_split: CreditSplit,
    #[cfg_attr(feature = "ts", ts(type = "InstructionLanguage"))]
    pub instruction_language: OrNewer<InstructionLanguage>,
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

contract!(IntensiveDay { pub date: String, pub periods: Option<(u8, u8)>, });

contract!(IntensiveSchedule {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub course_id: String, pub from: String, pub to: String, pub periods: (u8, u8),
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub days: Option<Vec<IntensiveDay>>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub room: Option<String>,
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
