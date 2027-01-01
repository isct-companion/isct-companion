//! What each setting may be. Every writer of one meets the same rules.
use super::{set_at, synced_preference};
use crate::error::RuleError;
use crate::school::departments::SyllabusDepartment;
use crate::workspace::checks::validate_contract;
use crate::workspace::class_groups::validate_class_groups;
use crate::workspace::contracts::Settings;
use crate::workspace::notifications::assignment_lead_minutes;
use crate::workspace::periods::{validate_teaching_periods, TeachingPeriod};
use crate::workspace::study_profile::{
    canonicalize_study_enrollments, StudyEnrollment, ADMISSION_YEARS,
};
use serde_json::{json, Value};

/// Enumerated preference values. Settings forms render their own option lists;
/// Core is the one owner of which values may be stored.
const PREFERENCE_CHOICES: &[(&str, &[&str])] = &[
    ("/appearance", &["system", "light", "dark"]),
    ("/theme", &["warm", "cool", "paper", "mist", "moss"]),
    ("/density", &["comfortable", "compact"]),
    ("/textSize", &["small", "medium", "large"]),
    ("/locale", &["en", "ja", "zh"]),
    ("/closeWindow", &["ask", "quit", "background"]),
    ("/contentLanguage", &["auto", "ja", "en"]),
    ("/mapsApp", &["apple", "google"]),
    ("/campusMapRoomView", &["flat", "overview"]),
    ("/notifications/localPermission", &["default", "denied", "granted"]),
    ("/subscriptionRefresh/frequency", &["daily"]),
];

const CLOUD_CHOICES: &[(&str, &[&str])] = &[("/provider", &["none", "google-drive", "icloud"])];

fn validate_choices(value: &Value, choices: &[(&str, &[&str])]) -> Result<(), RuleError> {
    for (pointer, allowed) in choices {
        let Some(stored) = value.pointer(pointer).filter(|value| !value.is_null()) else {
            continue;
        };
        if !stored
            .as_str()
            .is_some_and(|stored| allowed.contains(&stored))
        {
            return Err(RuleError::InvalidInput(format!(
                "setting {} must be one of {}",
                &pointer[1..],
                allowed.join(", ")
            )));
        }
    }
    Ok(())
}

/// A stored department is one of `departments.json`'s ids, exactly; every
/// reader looks it up with `SyllabusDepartment::by_id`.
fn validate_department(settings: &Value) -> Result<(), RuleError> {
    match settings
        .get("departmentId")
        .filter(|value| !value.is_null())
    {
        None => Ok(()),
        Some(id) if id.as_str().and_then(SyllabusDepartment::by_id).is_some() => Ok(()),
        Some(id) => Err(RuleError::InvalidInput(format!(
            "settings.departmentId {id} is not a department"
        ))),
    }
}

/// Checks the values present in whole settings or in one stored part of them.
fn validate_preference_values(settings: &Value) -> Result<(), RuleError> {
    assignment_lead_minutes(settings.get("notifications").unwrap_or(&Value::Null))?;

    if let Some(lead) = settings
        .pointer("/notifications/examLeadMinutes")
        .filter(|value| !value.is_null())
    {
        if !lead
            .as_u64()
            .is_some_and(|lead| (1..=10080).contains(&lead))
        {
            return Err(RuleError::InvalidInput(
                "Exam reminder time must be between 1 minute and 7 days.".into(),
            ));
        }
    }
    validate_choices(settings, PREFERENCE_CHOICES)?;
    validate_department(settings)?;
    settings
        .get("cloud")
        .map_or(Ok(()), |cloud| validate_choices(cloud, CLOUD_CHOICES))
}

pub fn validate_settings(settings: &Value) -> Result<(), RuleError> {
    validate_contract::<Settings>("settings", settings)?;
    validate_preference_values(settings)
}

fn validate_admission_year(profile: &Value) -> Result<(), RuleError> {
    match profile
        .get("admissionYear")
        .filter(|value| !value.is_null())
    {
        None => Ok(()),
        Some(year)
            if year
                .as_i64()
                .is_some_and(|year| ADMISSION_YEARS.contains(&year)) =>
        {
            Ok(())
        }
        Some(_) => Err(RuleError::InvalidInput(format!(
            "admission year must be between {} and {}",
            ADMISSION_YEARS.start(),
            ADMISSION_YEARS.end()
        ))),
    }
}

fn validate_study_enrollments(profile: &Value) -> Result<(), RuleError> {
    let Some(value) = profile.get("studyEnrollments") else {
        return Ok(());
    };
    let mut enrollments: Vec<StudyEnrollment> = serde_json::from_value(value.clone())
        .map_err(|error| RuleError::InvalidInput(format!("study stages are invalid: {error}")))?;
    let original_terms = enrollments
        .iter()
        .map(|enrollment| enrollment.admitted_term.clone())
        .collect::<Vec<_>>();
    canonicalize_study_enrollments(&mut enrollments)?;
    if enrollments
        .iter()
        .map(|enrollment| &enrollment.admitted_term)
        .ne(original_terms.iter())
    {
        return Err(RuleError::InvalidInput(
            "study stages must be ordered by admission term".into(),
        ));
    }
    Ok(())
}

/// Every writer of a settings row meets the same value rules.
pub fn validate_setting(key: &str, value: &Value) -> Result<(), RuleError> {
    match key {
        "devicePreferences" => validate_preference_values(value),
        key if synced_preference(key).is_some() => {
            let mut settings = json!({});
            if let Some(pointer) = synced_preference(key) {
                set_at(&mut settings, pointer, value.clone());
            }
            validate_preference_values(&settings)
        }
        "cloud" => validate_choices(value, CLOUD_CHOICES),
        "classGroups" => Ok(validate_class_groups(value)?),
        "academicProfile" => {
            validate_admission_year(value)?;
            validate_study_enrollments(value)?;
            if let Some(periods) = value
                .get("teachingPeriods")
                .filter(|value| !value.is_null())
            {
                let periods: Vec<TeachingPeriod> = serde_json::from_value(periods.clone())
                    .map_err(|error| {
                        RuleError::InvalidInput(format!("teaching periods are invalid: {error}"))
                    })?;
                validate_teaching_periods(&periods)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
