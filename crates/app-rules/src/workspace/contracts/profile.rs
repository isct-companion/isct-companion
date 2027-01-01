//! The academic profile, which the person fills in, and the GPA the school gives.
use super::{SourceRef, SyncMeta};
use crate::workspace::periods::TeachingPeriod;
use crate::workspace::study_profile::StudyEnrollment;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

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
