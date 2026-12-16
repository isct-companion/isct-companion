use super::*;
use crate::merge::{three_way, Changed};
use crate::study_profile::ADMISSION_YEARS;

const LEGACY_PREFERENCES: &str = "userPreferences";

/// Each preference that follows the person to every device is a settings
/// record of its own, so two devices that change different preferences both
/// keep their change (`approach/cloud-record-merge`): its key, and where it
/// sits in the settings.
pub(crate) const SYNCED_PREFERENCES: &[(&str, &str)] = &[
    ("preference.departmentId", "/departmentId"),
    ("preference.campusMapRoomView", "/campusMapRoomView"),
    ("preference.theme", "/theme"),
    // Each school site's CSS and script is its own field, the person's text
    // with the app's it was written from (`presets::updated`): an edit
    // of one must not replace another device's edit of the next.
    (
        "preference.customization.background",
        "/customization/background",
    ),
    (
        "preference.siteStyle.lms.css",
        "/customization/sites/lms/css",
    ),
    ("preference.siteStyle.lms.js", "/customization/sites/lms/js"),
    (
        "preference.siteStyle.kyomu.css",
        "/customization/sites/kyomu/css",
    ),
    (
        "preference.siteStyle.kyomu.js",
        "/customization/sites/kyomu/js",
    ),
    (
        "preference.siteStyle.sciencePortal.css",
        "/customization/sites/sciencePortal/css",
    ),
    (
        "preference.siteStyle.sciencePortal.js",
        "/customization/sites/sciencePortal/js",
    ),
    (
        "preference.siteStyle.tokyoPortal.css",
        "/customization/sites/tokyoPortal/css",
    ),
    (
        "preference.siteStyle.tokyoPortal.js",
        "/customization/sites/tokyoPortal/js",
    ),
    (
        "preference.siteStyle.tsubame.css",
        "/customization/sites/tsubame/css",
    ),
    (
        "preference.siteStyle.tsubame.js",
        "/customization/sites/tsubame/js",
    ),
    (
        "preference.siteStyle.syllabus.css",
        "/customization/sites/syllabus/css",
    ),
    (
        "preference.siteStyle.syllabus.js",
        "/customization/sites/syllabus/js",
    ),
    ("preference.customization.hooks", "/customization/hooks"),
    ("preference.notifications.classes", "/notifications/classes"),
    (
        "preference.notifications.classLeadMinutes",
        "/notifications/classLeadMinutes",
    ),
    ("preference.notifications.exams", "/notifications/exams"),
    (
        "preference.notifications.examLeadMinutes",
        "/notifications/examLeadMinutes",
    ),
    ("preference.notifications.quizzes", "/notifications/quizzes"),
    (
        "preference.notifications.assignments",
        "/notifications/assignments",
    ),
    (
        "preference.notifications.assignmentLeadMinutes",
        "/notifications/assignmentLeadMinutes",
    ),
];

/// A school site's CSS or script, kept as a `contracts::SiteText`.
fn is_site_style(key: &str) -> bool {
    key.starts_with("preference.siteStyle.")
}

/// Whether `value` can stand in the settings as the preference `key`. One of
/// another shape, which another build may have synced, must not: no view of
/// the settings would validate, and so no edit of anything could be saved.
pub(super) fn fits_preference(key: &str, value: &Value) -> bool {
    !is_site_style(key) || (value["text"].is_string() && value["base"].is_string())
}

/// Where the synced preference `key` sits in the settings.
pub(super) fn synced_preference(key: &str) -> Option<&'static str> {
    SYNCED_PREFERENCES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, pointer)| *pointer)
}

/// Old releases carried every synced preference in a single settings row.
pub(super) fn legacy_preference_rows(row: &Value) -> impl Iterator<Item = Value> + '_ {
    SYNCED_PREFERENCES.iter().filter_map(move |(key, pointer)| {
        // The site styles of those releases had another shape and are not
        // carried over.
        if row["key"] != LEGACY_PREFERENCES || is_site_style(key) {
            return None;
        }
        let settings = &row["value"];
        let value = settings.pointer(pointer).cloned().or_else(|| {
            let notifications = settings["notifications"].as_object()?;
            // The old reader made exams follow class reminders until they
            // acquired independent settings.
            match *pointer {
                "/notifications/exams" => {
                    Some(notifications.get("classes").cloned().unwrap_or(json!(true)))
                }
                "/notifications/examLeadMinutes" => Some(
                    notifications
                        .get("classLeadMinutes")
                        .cloned()
                        .unwrap_or(json!(10)),
                ),
                _ => None,
            }
        })?;
        let hash = content_hash(&value).ok()?;
        // The old revision counted edits across all preferences. Start each
        // field at its first revision and retain the old edit time and writer.
        Some(json!({
            "key": key,
            "value": value,
            "hash": hash,
            "rev": 1,
            "updatedAt": row["updatedAt"],
            "updatedBy": row["updatedBy"],
            "source": row["source"],
            "deletedAt": row["deletedAt"]
        }))
    })
}

pub(super) fn migrate_legacy_preferences(transaction: &Transaction<'_>) -> Result<(), DataError> {
    if read_setting(transaction, LEGACY_PREFERENCES)?.is_none() {
        return Ok(());
    }
    let local = read_settings_export(transaction)?;
    // Keep the old row readable in a downgrade and fill only missing fields.
    for row in local.iter().flat_map(legacy_preference_rows) {
        if !local.iter().any(|existing| existing["key"] == row["key"]) {
            import_setting(transaction, &row)?;
        }
    }
    Ok(())
}

/// `value` placed at `pointer` in `target`, replacing what was there.
pub(super) fn set_at(target: &mut Value, pointer: &str, value: Value) {
    let mut parts = pointer.trim_start_matches('/').split('/').peekable();
    let mut slot = target;
    while let Some(part) = parts.next() {
        if !slot.is_object() {
            *slot = json!({});
        }
        let Value::Object(object) = slot else {
            return;
        };
        if parts.peek().is_none() {
            object.insert(part.into(), value);
            return;
        }
        slot = object.entry(part).or_insert(Value::Null);
    }
}

/// The settings split into the synced preferences (key, place, value; null
/// when unset), this device's preferences and the cloud settings.
pub(super) fn settings_parts(
    settings: &Value,
) -> (Vec<(&'static str, &'static str, Value)>, Value, Value) {
    let synced = SYNCED_PREFERENCES
        .iter()
        .map(|(key, pointer)| {
            (
                *key,
                *pointer,
                settings.pointer(pointer).cloned().unwrap_or(Value::Null),
            )
        })
        .collect();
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
        "showGrades": settings.get("showGrades"),
        "campusVpnOnDemand": settings.get("campusVpnOnDemand"),
        "campusVpnPublishers": settings.get("campusVpnPublishers"),
        "siteConsents": settings.get("siteConsents"),
        "locale": settings.get("locale"),
        "contentLanguage": settings.get("contentLanguage"),
        "mapsApp": settings.get("mapsApp"),
        "subscriptionRefresh": settings.get("subscriptionRefresh").map(|refresh| json!({
            "frequency": refresh.get("frequency"),
            "allowCellular": refresh.get("allowCellular")
        })),
        // A per-device acknowledgement; it does not sync.
        "dataNoticeAcknowledgedAt": settings.get("dataNoticeAcknowledgedAt"),
        "backgroundNoticeShown": settings.get("backgroundNoticeShown"),
        "notifications": {"localPermission": settings.pointer("/notifications/localPermission")}
    });
    let cloud = settings
        .get("cloud")
        .map_or_else(|| json!({}), retire_providers);
    (synced, device, cloud)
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
const CLOUD_CHOICES: &[(&str, &[&str])] = &[("/provider", &["none", "google-drive", "icloud"])];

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
    match settings
        .get("departmentId")
        .filter(|value| !value.is_null())
    {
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
        "devicePreferences" => validate_preference_values(value),
        key if synced_preference(key).is_some() => {
            let mut settings = json!({});
            if let Some(pointer) = synced_preference(key) {
                set_at(&mut settings, pointer, value.clone());
            }
            validate_preference_values(&settings)
        }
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

/// Applies to `stored` the fields a form changed from what it was `shown`.
/// Fields the form left alone keep what is stored now; a field changed to
/// another value elsewhere meanwhile is a conflict
/// (`approach/workspace-revision-conflict`).
pub(crate) fn apply_form_edit(
    stored: &mut Value,
    shown: &Value,
    edited: &Value,
    label: &str,
) -> Result<(), DataError> {
    if !shown.is_object() || !edited.is_object() {
        return Err(format!("{label} must be an object").into());
    }
    let patch = settings_patch(shown, edited);
    if !unchanged_since(stored, shown, &patch) {
        return Err(DataError::conflict(format!(
            "{label} changed elsewhere since the form opened"
        )));
    }
    apply_preferences(stored, Value::Object(patch));
    Ok(())
}

/// Whether no field `patch` writes was changed to another value since the
/// form showed it, including a field that was absent.
fn unchanged_since(stored: &Value, shown: &Value, patch: &Map<String, Value>) -> bool {
    patch.iter().all(
        |(key, change)| match (stored.get(key), shown.get(key), change) {
            (
                Some(stored @ Value::Object(_)),
                Some(shown @ Value::Object(_)),
                Value::Object(change),
            ) => unchanged_since(stored, shown, change),
            (stored, shown, change) => {
                let mine = Some(change).filter(|change| !change.is_null());
                three_way(&shown, &mine, &stored) != Changed::Conflict
            }
        },
    )
}

/// The fields `edited` changed from `shown`, nested: a field it dropped or
/// set to null is null, which clears it (`apply_preferences`).
fn settings_patch(shown: &Value, edited: &Value) -> Map<String, Value> {
    let empty = Map::new();
    let shown = shown.as_object().unwrap_or(&empty);
    let edited = edited.as_object().unwrap_or(&empty);
    let mut patch = Map::new();
    for key in shown.keys().chain(edited.keys()) {
        let change = match (shown.get(key), edited.get(key)) {
            (_, None) => Some(Value::Null),
            (Some(old @ Value::Object(_)), Some(new @ Value::Object(_))) => {
                Some(Value::Object(settings_patch(old, new)))
                    .filter(|nested| nested.as_object().is_some_and(|nested| !nested.is_empty()))
            }
            (old, Some(new)) => (old != Some(new)).then(|| new.clone()),
        };
        if let Some(change) = change {
            patch.insert(key.clone(), change);
        }
    }
    patch
}

/// Stored preference parts are complete snapshots of their fields: a null
/// field was cleared and removes any default or legacy value beneath it.
pub(crate) fn apply_preferences(target: &mut Value, part: Value) {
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
