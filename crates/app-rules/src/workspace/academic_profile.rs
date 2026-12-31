//! The academic profile: what a saved one must be, and what the school's own
//! record of the person fills into a fresh one.
use crate::error::RuleError;
use crate::school::departments::SyllabusDepartment;
use crate::workspace::contracts::{
    AcademicProfile, AcademicYearConfig, GradePathEntry, QuarterStarts,
};
use crate::workspace::dates::parse_civil_date;
use crate::workspace::periods::validate_teaching_periods;
use crate::workspace::records::{array, text_or_empty};
use crate::workspace::study_profile::{canonicalize_study_enrollments, ADMISSION_YEARS};
use chrono::{Datelike, NaiveDate};
use serde_json::{json, Value};

/// The profile as it would be saved, or why it cannot be.
pub(crate) fn validate_academic_profile(
    profile: &AcademicProfile,
) -> Result<AcademicProfile, RuleError> {
    let invalid = |why: String| Err(RuleError::InvalidInput(why));
    let name = profile.name.trim();
    if name.is_empty() {
        return invalid("Academic profile needs a name".into());
    }
    let admission_year = profile.admission_year;
    if admission_year.is_some_and(|year| !ADMISSION_YEARS.contains(&i64::from(year))) {
        return invalid("Academic profile has an invalid admission year".into());
    }

    let mut grade_path = Vec::new();
    for (index, entry) in (1..).zip(&profile.grade_path) {
        let grade = entry.grade.trim();
        if grade.is_empty() {
            return invalid(format!("Grade path entry {index} needs a grade label"));
        }
        if entry.academic_year < 1900 {
            return invalid(format!("Grade path entry {index} has an invalid academic year"));
        }
        if grade_path
            .iter()
            .any(|known: &GradePathEntry| known.grade == grade)
        {
            return invalid("Grade labels must be unique".into());
        }
        grade_path.push(GradePathEntry {
            grade: grade.to_owned(),
            academic_year: entry.academic_year,
        });
    }

    let mut years = Vec::new();
    for (index, config) in (1..).zip(&profile.years) {
        let year = config.academic_year;
        if year < 1900 {
            return invalid(format!("Configured year {index} has an invalid academic year"));
        }
        if years
            .iter()
            .any(|known: &AcademicYearConfig| known.academic_year == year)
        {
            return invalid("Configured academic years must be unique".into());
        }
        validate_quarter_starts(index, config)?;
        years.push(config.clone());
    }
    years.sort_by_key(|config| config.academic_year);

    if let Some(table) = &profile.teaching_periods {
        validate_teaching_periods(table)?;
    }
    let mut study_enrollments = profile.study_enrollments.clone().unwrap_or_default();
    canonicalize_study_enrollments(&mut study_enrollments)?;
    Ok(AcademicProfile {
        name: name.to_owned(),
        admission_year,
        study_enrollments: Some(study_enrollments),
        teaching_periods: profile.teaching_periods.clone(),
        grade_path,
        years,
    })
}

/// The quarters of the `index`th configured year start in order. Like the
/// published calendars, a year's quarters start within that academic year, so
/// quarters of different years never overlap.
fn validate_quarter_starts(index: usize, config: &AcademicYearConfig) -> Result<(), RuleError> {
    let invalid = |why: String| Err(RuleError::InvalidInput(why));
    let QuarterStarts { q1, q2, q3, q4 } = &config.quarter_starts;
    let starts = [q1, q2, q3, q4].map(String::as_str);
    if starts.iter().any(|start| parse_civil_date(start).is_err()) {
        return invalid(format!("Configured year {index} needs valid starts for 1Q–4Q"));
    }
    if starts.windows(2).any(|pair| pair[1] <= pair[0]) {
        return invalid(format!("Configured year {index} quarter starts must be chronological"));
    }
    let year = config.academic_year;
    let (first, next) = (format!("{year}-04-01"), format!("{}-04-01", i64::from(year) + 1));
    let inside = |start: &&str| *start >= first.as_str() && *start < next.as_str();
    if !starts.iter().all(inside) {
        return invalid(format!(
            "Configured year {index} quarter starts must fall within academic year {year}"
        ));
    }
    Ok(())
}

/// Fills the department and a fresh study profile from the 教務 academic
/// identity; choices the person made win.
pub fn apply_school_identity(document: &mut Value, identity: &Value) {
    if text_or_empty(&document["settings"], "departmentId").is_empty() {
        if let Some(department) = SyllabusDepartment::all()
            .iter()
            .find(|d| d.name.ja.as_deref() == identity["department"].as_str())
        {
            document["settings"]["departmentId"] = department.id.clone().into();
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
        if document["academicProfile"]["admissionYear"].is_null() {
            document["academicProfile"]["admissionYear"] = date.year().into();
        }
        if array(&document["academicProfile"], "studyEnrollments").is_empty() && stage != "unknown"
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
            document["academicProfile"]["studyEnrollments"] = json!([enrollment]);
        }
    }
}
