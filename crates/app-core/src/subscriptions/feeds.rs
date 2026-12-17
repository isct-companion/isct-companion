//! Published feeds. Isct-Data checks their schema and cross-references at publication.
use super::SubscriptionError;
use crate::locale::Localized;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct SourceLink {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct DateRange {
    pub start: String,
    pub end: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum CalendarDayType {
    Holiday,
    NoClass,
    Replacement,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CalendarDay {
    pub date: String,
    #[serde(rename = "type")]
    pub(crate) day_type: CalendarDayType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) replacement_day: Option<u8>,
    pub label: Localized,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AcademicCalendar {
    pub(crate) schema_version: u32,
    pub(crate) academic_year: i32,
    pub source: Vec<SourceLink>,
    pub(crate) quarters: BTreeMap<String, DateRange>,
    pub days: Vec<CalendarDay>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) teaching_ranges: BTreeMap<String, Vec<DateRange>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) exam_ranges: BTreeMap<String, Vec<DateRange>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Credits {
    pub(crate) lecture: f64,
    pub(crate) exercise: f64,
    pub(crate) lab: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RecommendationMark {
    Required,
    Recommended,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecommendedCourse {
    pub(crate) category: Localized,
    pub level: u16,
    /// The code the department's table prints.
    pub code: String,
    /// Other codes the same subject is printed under, never `code` itself:
    /// the code a 他系開講科目 is taught under.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code_alias: Vec<String>,
    #[serde(default)]
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<RecommendationMark>,
    pub title: Localized,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) credits: Option<Credits>,
    #[serde(default)]
    pub(crate) competencies: Vec<u8>,
    #[serde(default)]
    pub content: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) source_pages: Vec<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) source_kind: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Department {
    pub id: String,
    pub name: Localized,
    pub(crate) syllabus_scope: String,
    pub(crate) unit_code: String,
    pub(crate) guide_pdf: String,
    pub(crate) recommended: Vec<RecommendedCourse>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Departments {
    pub(crate) schema_version: u32,
    pub(crate) admission_year: i32,
    pub source: Vec<SourceLink>,
    pub(crate) departments: Vec<Department>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FeedSource {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) landing_page_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) retrieved_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sha256: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImportantDateEntry {
    pub id: String,
    pub(crate) start_date: String,
    pub(crate) end_date: String,
    pub label: Localized,
    pub(crate) category: String,
    pub(crate) source_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) label_english_source: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImportantDates {
    pub(crate) schema_version: u32,
    pub(crate) academic_year: i32,
    pub(crate) timezone: String,
    pub source: Vec<FeedSource>,
    pub entries: Vec<ImportantDateEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExamEntry {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub quarter: String,
    pub(crate) course_code: String,
    pub date: String,
    pub label: Localized,
    pub(crate) source_ids: Vec<String>,
    pub room: Option<Localized>,
    #[serde(default)]
    pub periods: Option<Vec<u8>>,
    #[serde(default)]
    pub(crate) start_time: Option<String>,
    #[serde(default)]
    pub(crate) end_time: Option<String>,
    #[serde(default)]
    pub(crate) syllabus_course_id: Option<String>,
    #[serde(default)]
    pub(crate) class_label: Option<Localized>,
    #[serde(default)]
    pub notes: Option<Localized>,
    #[serde(default)]
    pub(crate) source_pages: Vec<u32>,
    #[serde(default)]
    pub(crate) rooms: Vec<Localized>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExamFeed {
    pub(crate) schema_version: u32,
    pub(crate) academic_year: i32,
    pub(crate) timezone: String,
    pub source: Vec<FeedSource>,
    pub entries: Vec<ExamEntry>,
}

/// The two datasets cut from the central exam timetable: its final-exam rows,
/// and its class rows (授業, including make-up classes) in the exam period.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExamFeedKind {
    Exams,
    ExamWeekClasses,
}

impl ExamFeedKind {
    pub(super) fn directory(self) -> &'static str {
        match self {
            Self::Exams => "exam",
            Self::ExamWeekClasses => "exam-week-classes",
        }
    }
    pub(super) fn row_prefix(self) -> &'static str {
        match self {
            Self::Exams => "exam",
            Self::ExamWeekClasses => "exam-week-class",
        }
    }
    pub(super) fn source_key_prefix(self) -> &'static str {
        match self {
            Self::Exams => "reference:exams",
            Self::ExamWeekClasses => "reference:exam-week-classes",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PublishedExamFeed {
    pub kind: ExamFeedKind,
    pub level: String,
    pub quarter: String,
    pub url: String,
    pub(crate) feed: ExamFeed,
}

/// One dated session of a course that does not meet every week.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClassSession {
    pub date: String,
    /// `orientation` and `exam` are for every group, `no-class` cancels the
    /// slot, `exercise` and `lab` are for `group` only.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClassScheduleEntry {
    pub id: String,
    pub(crate) course_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) class_label: Option<Localized>,
    pub(crate) offering_ids: Vec<String>,
    pub(crate) quarters: Vec<String>,
    pub(crate) source_ids: Vec<String>,
    pub sessions: Vec<ClassSession>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClassSchedules {
    pub(crate) schema_version: u32,
    pub(crate) academic_year: i32,
    pub(crate) timezone: String,
    pub source: Vec<FeedSource>,
    pub entries: Vec<ClassScheduleEntry>,
}

/// Isct-Data's subject registry (`subjects/v1/subjects.json`): one id of
/// its own per subject, with every code the subject is printed under, or
/// the subject it was merged into (`d/ty6xqz`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SubjectRegistry {
    pub subjects: Vec<SubjectEntry>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SubjectEntry {
    pub id: String,
    #[serde(default)]
    pub codes: Vec<String>,
    #[serde(default)]
    pub merged_into: Option<String>,
}

pub(super) fn object_mut<'a>(
    value: &'a mut Value,
    context: &str,
) -> Result<&'a mut serde_json::Map<String, Value>, SubscriptionError> {
    value.as_object_mut().ok_or_else(|| {
        SubscriptionError::Storage(format!("{context} did not serialize as an object"))
    })
}
