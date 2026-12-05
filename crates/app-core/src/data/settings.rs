use super::*;
use crate::study_profile::ADMISSION_YEARS;

pub(super) fn settings_parts(settings: &Value) -> (Value, Value, Value) {
    let user = json!({
        "departmentId": settings.get("departmentId"),
        "notifications": {
            "classes": settings.pointer("/notifications/classes"),
            "exams": settings.pointer("/notifications/exams"),
            "quizzes": settings.pointer("/notifications/quizzes"),
            "examLeadMinutes": settings.pointer("/notifications/examLeadMinutes"),
            "assignments": settings.pointer("/notifications/assignments"),
            "classLeadMinutes": settings.pointer("/notifications/classLeadMinutes"),
            "assignmentLeadMinutes": settings.pointer("/notifications/assignmentLeadMinutes")
        },
        "customization": settings.get("customization"),
        // The background theme follows the user to every device.
        "theme": settings.get("theme"),
        // How a room picked by name shows on the campus map, on every phone.
        "campusMapRoomView": settings.get("campusMapRoomView")
    });
    let device = json!({
        "lmsBilingualFilter": settings.get("lmsBilingualFilter"),
        "autoDownloadLimitMb": settings.get("autoDownloadLimitMb"),
        "autoCleanDays": settings.get("autoCleanDays"),
        "agentAccess": settings.get("agentAccess"),
        "appearance": settings.get("appearance"),
        "density": settings.get("density"),
        "textSize": settings.get("textSize"),
        "automaticAppUpdates": settings.get("automaticAppUpdates"),
        // Which builds each device runs differs, so what it offers does too.
        "appUpdateChecks": settings.get("appUpdateChecks"),
        "skippedAppVersion": settings.get("skippedAppVersion"),
        "restoreSchoolPage": settings.get("restoreSchoolPage"),
        "closeWindow": settings.get("closeWindow"),
        "activeSchoolSite": settings.get("activeSchoolSite"),
        "schoolWebZoom": settings.get("schoolWebZoom"),
        "showGrades": settings.get("showGrades"),
        "campusVpnOnDemand": settings.get("campusVpnOnDemand"),
        "campusVpnPublishers": settings.get("campusVpnPublishers"),
        "siteConsents": settings.get("siteConsents"),
        "locale": settings.get("locale"),
        "contentLanguage": settings.get("contentLanguage"),
        "mapsApp": settings.get("mapsApp"),
        "subscriptionRefresh": settings.get("subscriptionRefresh"),
        // A per-device acknowledgement; it does not sync.
        "dataNoticeAcknowledgedAt": settings.get("dataNoticeAcknowledgedAt"),
        "notifications": {"localPermission": settings.pointer("/notifications/localPermission")}
    });
    let cloud = settings
        .get("cloud")
        .map_or_else(|| json!({}), retire_providers);
    (user, device, cloud)
}

/// The cloud settings with providers this app no longer offers turned off.
/// Early releases could store `onedrive`; it reads and saves as `none`.
pub(super) fn retire_providers(cloud: &Value) -> Value {
    let mut cloud = cloud.clone();
    if cloud.get("provider").and_then(Value::as_str) == Some("onedrive") {
        cloud["provider"] = json!("none");
    }
    cloud
}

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
    (
        "/notifications/localPermission",
        &["default", "denied", "granted"],
    ),
    ("/subscriptionRefresh/frequency", &["daily"]),
];
const CLOUD_CHOICES: &[(&str, &[&str])] = &[
    ("/provider", &["none", "google-drive", "icloud"]),
    (
        "/conflict",
        &["keep-current", "use-latest", "resolve-manually"],
    ),
];

pub(super) fn validate_choices(
    value: &Value,
    choices: &[(&str, &[&str])],
) -> Result<(), DataError> {
    for (pointer, allowed) in choices {
        let Some(stored) = value.pointer(pointer).filter(|value| !value.is_null()) else {
            continue;
        };
        if !stored
            .as_str()
            .is_some_and(|stored| allowed.contains(&stored))
        {
            return Err(DataError::InvalidInput(format!(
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
fn validate_department(settings: &Value) -> Result<(), DataError> {
    match settings.get("departmentId").filter(|value| !value.is_null()) {
        None => Ok(()),
        Some(id)
            if id
                .as_str()
                .and_then(crate::course_query::SyllabusDepartment::by_id)
                .is_some() =>
        {
            Ok(())
        }
        Some(id) => Err(DataError::InvalidInput(format!(
            "settings.departmentId {id} is not a department"
        ))),
    }
}

/// Checks the values present in whole settings or in one stored part of them.
pub(super) fn validate_preference_values(settings: &Value) -> Result<(), DataError> {
    crate::schedule::assignment_lead_minutes(
        settings.get("notifications").unwrap_or(&Value::Null),
    )?;

    if let Some(lead) = settings
        .pointer("/notifications/examLeadMinutes")
        .filter(|value| !value.is_null())
    {
        if !lead
            .as_u64()
            .is_some_and(|lead| (1..=10080).contains(&lead))
        {
            return Err(DataError::InvalidInput(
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

pub(super) fn validate_settings(settings: &Value) -> Result<(), DataError> {
    validate_contract::<crate::contracts::Settings>("settings", settings)?;
    validate_preference_values(settings)
}

pub(crate) fn validate_admission_year(profile: &Value) -> Result<(), DataError> {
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
        Some(_) => Err(DataError::InvalidInput(format!(
            "admission year must be between {} and {}",
            ADMISSION_YEARS.start(),
            ADMISSION_YEARS.end()
        ))),
    }
}

pub(super) fn validate_study_enrollments(profile: &Value) -> Result<(), DataError> {
    let Some(value) = profile.get("studyEnrollments") else {
        return Ok(());
    };
    let mut enrollments: Vec<crate::study_profile::StudyEnrollment> =
        serde_json::from_value(value.clone()).map_err(|error| {
            DataError::InvalidInput(format!("study stages are invalid: {error}"))
        })?;
    let original_terms = enrollments
        .iter()
        .map(|enrollment| enrollment.admitted_term.clone())
        .collect::<Vec<_>>();
    crate::study_profile::canonicalize_study_enrollments(&mut enrollments)
        .map_err(|error| DataError::InvalidInput(error.to_string()))?;
    if enrollments
        .iter()
        .map(|enrollment| &enrollment.admitted_term)
        .ne(original_terms.iter())
    {
        return Err(DataError::InvalidInput(
            "study stages must be ordered by admission term".into(),
        ));
    }
    Ok(())
}

/// Every writer of a settings row meets the same value rules.
pub(super) fn validate_setting(key: &str, value: &Value) -> Result<(), DataError> {
    match key {
        "userPreferences" | "devicePreferences" => validate_preference_values(value),
        "cloud" => validate_choices(value, CLOUD_CHOICES),
        "classGroups" => Ok(crate::schedule::validate_class_groups(value)?),
        "academicProfile" => {
            validate_admission_year(value)?;
            validate_study_enrollments(value)?;
            if let Some(periods) = value
                .get("teachingPeriods")
                .filter(|value| !value.is_null())
            {
                let periods: Vec<crate::schedule::TeachingPeriod> =
                    serde_json::from_value(periods.clone()).map_err(|error| {
                        DataError::InvalidInput(format!("teaching periods are invalid: {error}"))
                    })?;
                crate::schedule::validate_teaching_periods(&periods)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Stored preference parts are complete snapshots of their fields: a null
/// field was cleared and removes any default or legacy value beneath it.
pub(super) fn apply_preferences(target: &mut Value, part: Value) {
    let (Some(target), Value::Object(part)) = (target.as_object_mut(), part) else {
        return;
    };
    for (key, value) in part {
        if value.is_null() {
            target.remove(&key);
        } else if value.is_object() && target.get(&key).is_some_and(Value::is_object) {
            if let Some(child) = target.get_mut(&key) {
                apply_preferences(child, value);
            }
        } else {
            target.insert(key, value);
        }
    }
}
