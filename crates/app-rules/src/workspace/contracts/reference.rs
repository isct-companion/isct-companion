//! What the school publishes for everyone: the academic calendar, the study
//! guides, important dates, class schedules and exams,
//! and what of it this device follows.
use super::{CreditSplit, Quarter, SourceRef, SyncMeta};
use crate::text::locale::Localized;
use crate::workspace::class_groups::ClassGroup;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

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

contract!(Subscription {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    /// Always `PUBLIC_INDEX` and never read; kept only because 1.4.2 rejects
    /// a synced row without it (slotledger n5v4q6).
    pub url: String,
    #[cfg_attr(feature = "ts", ts(type = "(typeof REFERENCE_KINDS)[number]"))] pub kind: String, pub enabled: bool,
});
