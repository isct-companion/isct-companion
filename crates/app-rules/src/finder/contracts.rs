//! Shell contracts for finder projections; catalog rows read in the content
//! language.
use super::Value;
use crate::finder::clash::FinderClash;
use crate::finder::conditions::Condition;
use crate::finder::Recommendation;
use crate::workspace::contracts::{ClassFormat, CreditSplit, Quarter};
use crate::workspace::study_profile::CourseEligibility;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct TimeValue {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub day: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub from: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub to: Option<u8>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct FinderCourse {
    pub id: String,
    pub code: String,
    pub year: i32,
    pub(crate) quarters: Vec<Quarter>,
    pub title: String,
    pub instructors: Vec<String>,
    pub credits: CreditSplit,
    pub instruction_language: String,
    pub format: ClassFormat,
    pub schedule: Vec<FinderSchedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unit_code: Option<String>,
    pub syllabus_url: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct FinderSchedule {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub day: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub periods: Option<(u8, u8)>,
    /// As shown (`crate::rooms`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub room: Option<String>,
}
/// One search result with what its row shows: whether it is on the
/// timetable, what it would clash with there, its credits, its
/// eligibility when that is not plainly allowed, and its 教務 recommendation.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct FinderRowView {
    // Shared with the cached catalog; serializes as the row itself.
    #[cfg_attr(feature = "ts", ts(type = "FinderCourse"))]
    pub course: Arc<Value>,
    /// The labels of the either-or conditions this row met.
    pub matched: Vec<String>,
    /// It is on the timetable an add would put it on.
    pub placed: bool,
    /// What adding it would put it beside.
    pub clashes: Vec<FinderClash>,
    pub credits: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub eligibility: Option<CourseEligibility>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recommended: Option<Recommendation>,
    pub standing: RowStanding,
    /// The quarters a planned or awaiting `standing` names.
    pub terms: Vec<String>,
    /// The subjects of which one class is planned, so picking this class
    /// drops a pick of another (`SubjectIndex::one_class_of`); none for a
    /// wellness practical's class, which counts in pairs and stays open
    /// whatever another class of it is.
    pub one_class_of: Vec<String>,
}

/// Which course levels a search lists, as this device's
/// `settings.finderLevels` says: 100 to 300, 400 and up, or both.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum FinderLevels {
    #[default]
    All,
    Lower,
    Upper,
}
impl FinderLevels {
    pub(crate) fn stored(workspace: &Value) -> Self {
        match workspace
            .pointer("/settings/finderLevels")
            .and_then(Value::as_str)
        {
            Some("lower") => Self::Lower,
            Some("upper") => Self::Upper,
            _ => Self::All,
        }
    }
    /// Whether a course of `level` is listed; one whose level cannot be read
    /// always is.
    pub(crate) fn keeps(self, level: Option<u64>) -> bool {
        match (self, level) {
            (Self::Lower, Some(level)) => level < 400,
            (Self::Upper, Some(level)) => level >= 400,
            _ => true,
        }
    }
}

/// Where a result stands for the plan. Results are listed in this order,
/// so what can go on the timetable as it is comes first.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum RowStanding {
    /// Fits the timetable, or meets only an event of one's own or a
    /// candidate.
    Open,
    /// Meets a chosen course (`FinderRowView::clashes` names it).
    Clash,
    /// On the timetable an add would put it on already.
    Placed,
    /// Its subject is planned already, in another quarter or class
    /// (`FinderRowView::terms`): not added again.
    Planned,
    /// Its subject was taken in a quarter that is over and awaits that grade
    /// (`FinderRowView::terms`): not added again unless failed.
    Awaiting,
    /// Passed already: shown, never suggested or added again.
    Passed,
    /// This study profile cannot newly plan it.
    Ineligible,
}

/// How many results stand each way, of all that match.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct StandingCount {
    pub standing: RowStanding,
    pub count: usize,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Suggestion {
    Category {
        key: String,
        label: String,
    },
    Condition {
        key: String,
        condition: Condition,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        count: i64,
    },
    Course {
        row: FinderRowView,
        /// The course misses a condition already chosen: a typed name finds
        /// a course in any quarter or department, listed after the ones that
        /// fit and shown as outside the filters.
        outside: bool,
    },
    Text {
        key: String,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        count: i64,
    },
}
