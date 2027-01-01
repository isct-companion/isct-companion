//! The settings: which of them follow the person to every device and which stay
//! on this one.
use crate::text::locale::ContentLanguage;
use crate::workspace::contracts;
use crate::workspace::versions::content_hash;
use serde_json::{json, Value};

mod form;
mod values;

pub use form::{apply_form_edit, apply_preferences};
pub use values::{validate_setting, validate_settings};

impl contracts::Settings {
    /// The language school text shows in.
    pub fn language(&self) -> ContentLanguage {
        ContentLanguage::chosen(self.content_language.as_deref(), &self.locale)
    }
}

pub const LEGACY_PREFERENCES: &str = "userPreferences";

/// Each preference that follows the person to every device is a settings
/// record of its own, so two devices that change different preferences both
/// keep their change (`approach/cloud-record-merge`): its key, and where it
/// sits in the settings.
pub const SYNCED_PREFERENCES: &[(&str, &str)] = &[
    ("preference.departmentId", "/departmentId"),
    ("preference.campusMapRoomView", "/campusMapRoomView"),
    ("preference.theme", "/theme"),
    // Each school site's CSS and script is its own field, the person's text
    // with the app's it was written from (`presets::updated`): an edit
    // of one must not replace another device's edit of the next.
    ("preference.customization.background", "/customization/background"),
    ("preference.siteStyle.lms.css", "/customization/sites/lms/css"),
    ("preference.siteStyle.lms.js", "/customization/sites/lms/js"),
    ("preference.siteStyle.kyomu.css", "/customization/sites/kyomu/css"),
    ("preference.siteStyle.kyomu.js", "/customization/sites/kyomu/js"),
    (
        "preference.siteStyle.sciencePortal.css",
        "/customization/sites/sciencePortal/css",
    ),
    ("preference.siteStyle.sciencePortal.js", "/customization/sites/sciencePortal/js"),
    ("preference.siteStyle.tokyoPortal.css", "/customization/sites/tokyoPortal/css"),
    ("preference.siteStyle.tokyoPortal.js", "/customization/sites/tokyoPortal/js"),
    ("preference.siteStyle.tsubame.css", "/customization/sites/tsubame/css"),
    ("preference.siteStyle.tsubame.js", "/customization/sites/tsubame/js"),
    ("preference.siteStyle.syllabus.css", "/customization/sites/syllabus/css"),
    ("preference.siteStyle.syllabus.js", "/customization/sites/syllabus/js"),
    ("preference.customization.hooks", "/customization/hooks"),
    ("preference.notifications.classes", "/notifications/classes"),
    ("preference.notifications.classLeadMinutes", "/notifications/classLeadMinutes"),
    ("preference.notifications.exams", "/notifications/exams"),
    ("preference.notifications.examLeadMinutes", "/notifications/examLeadMinutes"),
    ("preference.notifications.quizzes", "/notifications/quizzes"),
    ("preference.notifications.assignments", "/notifications/assignments"),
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
pub fn fits_preference(key: &str, value: &Value) -> bool {
    !is_site_style(key) || (value["text"].is_string() && value["base"].is_string())
}

/// Where the synced preference `key` sits in the settings.
pub fn synced_preference(key: &str) -> Option<&'static str> {
    SYNCED_PREFERENCES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, pointer)| *pointer)
}

/// Old releases carried every synced preference in a single settings row.
pub fn legacy_preference_rows(row: &Value) -> impl Iterator<Item = Value> + '_ {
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

/// `value` placed at `pointer` in `target`, replacing what was there.
pub fn set_at(target: &mut Value, pointer: &str, value: Value) {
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
pub fn settings_parts(
    settings: &Value,
) -> (Vec<(&'static str, &'static str, Value)>, Value, Value) {
    let synced = SYNCED_PREFERENCES
        .iter()
        .map(|(key, pointer)| {
            (*key, *pointer, settings.pointer(pointer).cloned().unwrap_or(Value::Null))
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
pub fn retire_providers(cloud: &Value) -> Value {
    let mut cloud = cloud.clone();
    if cloud.get("provider").and_then(Value::as_str) == Some("onedrive") {
        cloud["provider"] = json!("none");
    }
    cloud
}
