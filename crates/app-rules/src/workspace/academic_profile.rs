//! The academic profile: what a saved one must be, and what the school's own
//! record of the person fills into a fresh one.
use crate::error::RuleError;
use crate::school::departments::SyllabusDepartment;
use crate::workspace::dates::{parse_civil_date, QUARTERS};
use crate::workspace::periods::{validate_teaching_periods, TeachingPeriod};
use crate::workspace::records::{array, text_or_empty};
use crate::workspace::study_profile::{
    canonicalize_study_enrollments, StudyEnrollment, ADMISSION_YEARS,
};
use chrono::{Datelike, NaiveDate};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// The year the person was admitted (`academicProfile.admissionYear`).
pub(crate) fn admission_year(workspace: &Value) -> Option<i32> {
    workspace
        .pointer("/academicProfile/admissionYear")
        .and_then(Value::as_i64)
        .and_then(|year| i32::try_from(year).ok())
}

/// The four years of a degree from the person's admission.
pub(crate) fn degree_years(workspace: &Value) -> Option<std::ops::RangeInclusive<i32>> {
    admission_year(workspace).map(|admitted| admitted..=admitted + 3)
}

/// The department the person chose (`settings.departmentId`), if any.
pub(crate) fn department_setting(workspace: &Value) -> Option<&str> {
    workspace
        .pointer("/settings/departmentId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

pub(crate) fn validate_academic_profile(profile: &Value) -> Result<Value, RuleError> {
    let input = profile
        .as_object()
        .ok_or_else(|| RuleError::InvalidInput("Academic profile must be an object".into()))?;
    let name = input
        .get("name")
        .and_then(Value::as_str)
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| RuleError::InvalidInput("Academic profile needs a name".into()))?
        .trim();
    if input
        .get("admissionYear")
        .is_some_and(|v| !v.is_null() && v.as_i64().is_none_or(|y| !ADMISSION_YEARS.contains(&y)))
    {
        return Err(RuleError::InvalidInput(
            "Academic profile has an invalid admission year".into(),
        ));
    }
    let grade_path =
        required_array(input, "gradePath", "Academic profile needs a grade path array")?;
    let mut grades = HashSet::new();
    let mut normalized_grades = Vec::new();
    for (index, row) in grade_path.iter().enumerate() {
        let object = row.as_object().ok_or_else(|| {
            RuleError::InvalidInput(format!("Grade path entry {} must be an object", index + 1))
        })?;
        let grade = object
            .get("grade")
            .and_then(Value::as_str)
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| {
                RuleError::InvalidInput(format!(
                    "Grade path entry {} needs a grade label",
                    index + 1
                ))
            })?
            .trim();
        let year = object
            .get("academicYear")
            .and_then(Value::as_i64)
            .filter(|v| *v >= 1900)
            .ok_or_else(|| {
                RuleError::InvalidInput(format!(
                    "Grade path entry {} has an invalid academic year",
                    index + 1
                ))
            })?;
        if !grades.insert(grade.to_owned()) {
            return Err(RuleError::InvalidInput("Grade labels must be unique".into()));
        }
        normalized_grades.push(serde_json::json!({"grade":grade,"academicYear":year}));
    }
    let years = required_array(input, "years", "Academic profile needs a configured years array")?;
    let mut configured = HashSet::new();
    let mut normalized_years = Vec::new();
    for (index, row) in years.iter().enumerate() {
        let object = row.as_object().ok_or_else(|| {
            RuleError::InvalidInput(format!("Configured year {} must be an object", index + 1))
        })?;
        let year = object
            .get("academicYear")
            .and_then(Value::as_i64)
            .filter(|v| *v >= 1900)
            .ok_or_else(|| {
                RuleError::InvalidInput(format!(
                    "Configured year {} has an invalid academic year",
                    index + 1
                ))
            })?;
        if !configured.insert(year) {
            return Err(RuleError::InvalidInput("Configured academic years must be unique".into()));
        }
        let starts = object
            .get("quarterStarts")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                RuleError::InvalidInput(format!(
                    "Configured year {} needs quarter starts",
                    index + 1
                ))
            })?;
        let values: Vec<_> = QUARTERS
            .iter()
            .map(|q| starts.get(*q).and_then(Value::as_str))
            .collect();
        if values
            .iter()
            .any(|v| v.is_none_or(|v| parse_civil_date(v).is_err()))
        {
            return Err(RuleError::InvalidInput(format!(
                "Configured year {} needs valid starts for 1Q–4Q",
                index + 1
            )));
        }
        if values.windows(2).any(|w| w[1] <= w[0]) {
            return Err(RuleError::InvalidInput(format!(
                "Configured year {} quarter starts must be chronological",
                index + 1
            )));
        }
        // Like the published calendars: a year's quarters start within that
        // academic year, so quarters of different years never overlap.
        let (first, next) = (format!("{year}-04-01"), format!("{}-04-01", year + 1));
        if values
            .iter()
            .flatten()
            .any(|v| *v < first.as_str() || *v >= next.as_str())
        {
            return Err(RuleError::InvalidInput(format!(
                "Configured year {} quarter starts must fall within academic year {year}",
                index + 1
            )));
        }
        normalized_years.push(serde_json::json!({"academicYear":year,"quarterStarts":starts}));
    }
    normalized_years.sort_by_key(|r| r.get("academicYear").and_then(Value::as_i64));
    let mut output = Map::new();
    output.insert("name".into(), Value::String(name.into()));
    if let Some(year) = input.get("admissionYear").filter(|v| !v.is_null()) {
        output.insert("admissionYear".into(), year.clone());
    }
    output.insert("gradePath".into(), Value::Array(normalized_grades));
    output.insert("years".into(), Value::Array(normalized_years));
    let periods: Option<Vec<TeachingPeriod>> =
        serde_json::from_value(input.get("teachingPeriods").cloned().unwrap_or(Value::Null))
            .map_err(|error| RuleError::InvalidInput(error.to_string()))?;
    if let Some(table) = &periods {
        validate_teaching_periods(table)?;
    }
    output.insert(
        "teachingPeriods".into(),
        serde_json::to_value(periods)
            .map_err(|error| RuleError::Compatibility(error.to_string()))?,
    );
    let mut enrollments: Vec<StudyEnrollment> = serde_json::from_value(
        input
            .get("studyEnrollments")
            .filter(|value| !value.is_null())
            .cloned()
            .unwrap_or_else(|| Value::Array(vec![])),
    )
    .map_err(|error| RuleError::InvalidInput(error.to_string()))?;
    canonicalize_study_enrollments(&mut enrollments)?;
    output.insert(
        "studyEnrollments".into(),
        serde_json::to_value(enrollments)
            .map_err(|error| RuleError::Compatibility(error.to_string()))?,
    );
    Ok(Value::Object(output))
}
fn required_array<'a>(
    input: &'a Map<String, Value>,
    key: &str,
    message: &str,
) -> Result<&'a Vec<Value>, RuleError> {
    input
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| RuleError::InvalidInput(message.into()))
}

/// Fills the department and a fresh study profile from the 教務 academic
/// identity; choices the person made win.
pub fn apply_school_identity(workspace: &mut Value, identity: &Value) {
    if text_or_empty(&workspace["settings"], "departmentId").is_empty() {
        if let Some(department) = SyllabusDepartment::all()
            .iter()
            .find(|d| d.name.ja.as_deref() == identity["department"].as_str())
        {
            workspace["settings"]["departmentId"] = department.id.clone().into();
        }
    }
    if let Ok(date) = NaiveDate::parse_from_str(text_or_empty(identity, "admittedOn"), "%Y-%m-%d") {
        let programme = text_or_empty(identity, "programme");
        let stage = if programme.contains("学士") {
            "undergraduate"
        } else if programme.contains("修士") {
            "master"
        } else if programme.contains("博士") {
            "doctoral"
        } else if programme.contains("専門職") {
            "professional"
        } else {
            "unknown"
        };
        // Existing user choices win; a fresh profile uses the official entry date.
        if workspace["academicProfile"]["admissionYear"].is_null() {
            workspace["academicProfile"]["admissionYear"] = date.year().into();
        }
        if array(&workspace["academicProfile"], "studyEnrollments").is_empty() && stage != "unknown"
        {
            let quarter = match date.month() {
                4..=6 => 1,
                7..=9 => 2,
                10..=12 => 3,
                _ => 4,
            };
            let year = date.year() - i32::from(date.month() < 4);
            let category = text_or_empty(identity, "entryCategory");
            let kind = if category.contains("編入") {
                "transfer"
            } else if ["前期日程", "後期日程", "一般", "推薦", "総合型"]
                .iter()
                .any(|v| category.contains(v))
            {
                "regular"
            } else {
                "unknown"
            };
            let mut enrollment =
                json!({"stage":stage,"entryKind":kind,"admittedTerm":format!("{year}-{quarter}Q")});
            if kind == "regular" {
                enrollment["entryGrade"] = json!(1);
            }
            workspace["academicProfile"]["studyEnrollments"] = json!([enrollment]);
        }
    }
}
