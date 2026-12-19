//! The red or white group the person chose for each semester's alternating
//! classes. Which of them meets when is `schedule::alternation`'s.
use crate::error::RuleError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// The two halves of a 物理学演習・実験 class, which meet in turns.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ClassGroup {
    Red,
    White,
}

/// The two quarter ids ("2026-3Q", "2026-4Q") of a semester key.
pub(crate) fn semester_terms(semester: &str) -> Option<[String; 2]> {
    let (year, quarters) = semester.split_once('-')?;
    if year.len() != 4 || !year.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match quarters {
        "1Q2Q" => Some([format!("{year}-1Q"), format!("{year}-2Q")]),
        "3Q4Q" => Some([format!("{year}-3Q"), format!("{year}-4Q")]),
        _ => None,
    }
}

pub fn validate_semester(semester: &str) -> Result<(), RuleError> {
    semester_terms(semester)
        .map(|_| ())
        .ok_or_else(|| RuleError::InvalidInput("semester is invalid".into()))
}

/// `classGroups` maps semesters to "red" or "white".
pub(crate) fn validate_class_groups(value: &Value) -> Result<(), RuleError> {
    let groups = value
        .as_object()
        .ok_or_else(|| RuleError::InvalidInput("class groups are invalid".into()))?;
    for (semester, group) in groups {
        validate_semester(semester)?;
        if !matches!(group.as_str(), Some("red" | "white")) {
            return Err(RuleError::InvalidInput("class groups are invalid".into()));
        }
    }
    Ok(())
}
