//! The settings a phone shows and changes, as typed values: the
//! `Preferences` query and the `SetPreference` intent. The desktop's settings
//! forms edit the whole `Settings` contract (`WorkspaceIntent::UpdateSettings`);
//! the phones read and set these fields only (slotledger ezxjfn).
use super::{
    assignment_lead_minutes, notification_preferences, reminder_lead_options, ReminderLeadOptions,
    ScheduleError,
};
use crate::lifecycle::SchoolSite;
use crate::school_browser::presets;
use crate::study_profile::StudyEnrollment;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// The settings the phones' screens read, resolved the way reminders and
/// read models use them.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub locale: String,
    pub content_language: String,
    pub theme: String,
    /// `ask` lists the fields two devices both changed (`SyncConflicts`);
    /// `latest` takes the newer value.
    pub sync_conflicts: String,
    pub maps_app: String,
    pub campus_map_room_view: String,
    pub lms_bilingual_filter: bool,
    pub app_update_checks: bool,
    pub department_id: Option<String>,
    /// Reference data may update on cellular data.
    pub allow_cellular: bool,
    pub notifications: NotificationChoices,
    pub reminder_lead_options: ReminderLeadOptions,
    /// The school sites whose pages the app can restyle.
    pub site_styles: Vec<SiteStyle>,
}

/// A school site the app has a look for (`school_browser::presets`).
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SiteStyle {
    pub site: SchoolSite,
    /// This device applies it; off by default.
    pub on: bool,
    /// The person's own CSS or script stands in the place of the app's.
    pub edited: bool,
}

/// The CSS and script a school site's pages take while its styles are on:
/// the person's where they saved some, the app's otherwise.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SiteStyleSource {
    pub css: String,
    pub js: String,
    /// Places the app changed since the person saved theirs that they had
    /// changed too, and which stay theirs until they save again.
    pub kept: u32,
}

/// The reminder switches and times as stored, each resolved to one value.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct NotificationChoices {
    pub classes: bool,
    pub class_lead_minutes: u32,
    pub exams: bool,
    pub exam_lead_minutes: u32,
    pub quizzes: bool,
    pub assignments: bool,
    pub assignment_lead_minutes: Vec<u32>,
    #[cfg_attr(feature = "ts", ts(type = "NotificationPermission"))]
    pub local_permission: String,
}

/// One setting a phone changes. Core validates the value as for any settings
/// write.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(
    tag = "name",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Preference {
    Locale {
        value: String,
    },
    ContentLanguage {
        value: String,
    },
    Theme {
        value: String,
    },
    SyncConflicts {
        value: String,
    },
    MapsApp {
        value: String,
    },
    CampusMapRoomView {
        value: String,
    },
    LmsBilingualFilter {
        on: bool,
    },
    AppUpdateChecks {
        on: bool,
    },
    SkippedAppVersion {
        version: String,
    },
    /// `None` clears the chosen department.
    DepartmentId {
        id: Option<String>,
    },
    AllowCellular {
        on: bool,
    },
    Classes {
        on: bool,
    },
    ClassLeadMinutes {
        minutes: u32,
    },
    Exams {
        on: bool,
    },
    ExamLeadMinutes {
        minutes: u32,
    },
    Quizzes {
        on: bool,
    },
    Assignments {
        on: bool,
    },
    AssignmentLeadMinutes {
        minutes: Vec<u32>,
    },
    NotificationPermission {
        state: String,
    },
    /// Whether this device restyles a school site's pages (off by default).
    SiteStylesOn {
        site: SchoolSite,
        on: bool,
    },
    /// The same for every site the app has a look for, at once.
    AllSiteStylesOn {
        on: bool,
    },
    /// The person's CSS and script in the place of the app's for a school
    /// site; either one blank or the same as the app's keeps the app's. What
    /// later versions of the app change is merged into theirs.
    SiteStyles {
        site: SchoolSite,
        css: String,
        js: String,
    },
}

impl Preference {
    /// The settings fields this change sets, nested as in `Settings`; a null
    /// clears its field (`data::apply_preferences`).
    pub(crate) fn patch(&self) -> Value {
        let notification = |name: &str, value: Value| json!({ "notifications": { name: value } });
        match self {
            Self::Locale { value } => json!({ "locale": value }),
            Self::ContentLanguage { value } => json!({ "contentLanguage": value }),
            Self::Theme { value } => json!({ "theme": value }),
            Self::SyncConflicts { value } => json!({ "syncConflicts": value }),
            Self::MapsApp { value } => json!({ "mapsApp": value }),
            Self::CampusMapRoomView { value } => json!({ "campusMapRoomView": value }),
            Self::LmsBilingualFilter { on } => json!({ "lmsBilingualFilter": on }),
            Self::AppUpdateChecks { on } => json!({ "appUpdateChecks": on }),
            Self::SkippedAppVersion { version } => json!({ "skippedAppVersion": version }),
            Self::DepartmentId { id } => json!({ "departmentId": id }),
            Self::AllowCellular { on } => {
                json!({ "subscriptionRefresh": { "frequency": "daily", "allowCellular": on } })
            }
            Self::Classes { on } => notification("classes", json!(on)),
            Self::ClassLeadMinutes { minutes } => notification("classLeadMinutes", json!(minutes)),
            Self::Exams { on } => notification("exams", json!(on)),
            Self::ExamLeadMinutes { minutes } => notification("examLeadMinutes", json!(minutes)),
            Self::Quizzes { on } => notification("quizzes", json!(on)),
            Self::Assignments { on } => notification("assignments", json!(on)),
            Self::AssignmentLeadMinutes { minutes } => {
                notification("assignmentLeadMinutes", json!(minutes))
            }
            Self::NotificationPermission { state } => notification("localPermission", json!(state)),
            Self::SiteStylesOn { site, on } => match presets::settings_key(*site) {
                Some(key) => json!({ "siteConsents": { key: on } }),
                None => json!({}),
            },
            Self::AllSiteStylesOn { on } => {
                let consents: serde_json::Map<String, Value> = presets::SITES
                    .into_iter()
                    .filter_map(presets::settings_key)
                    .map(|key| (key.to_owned(), json!(on)))
                    .collect();
                json!({ "siteConsents": consents })
            }
            Self::SiteStyles { site, css, js } => {
                let (Some(key), Some(preset)) =
                    (presets::settings_key(*site), presets::of_site(*site))
                else {
                    return json!({});
                };
                let own = |text: &str, preset: &str| {
                    if text == preset || text.trim().is_empty() {
                        json!({ "text": "", "base": "" })
                    } else {
                        json!({ "text": text, "base": preset })
                    }
                };
                json!({ "customization": { "sites": { key: {
                    "css": own(css, preset.css),
                    "js": own(js, preset.js),
                } } } })
            }
        }
    }
}

/// The study history the phones' study-profile screen edits.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct StudyProfileView {
    pub admission_year: Option<i32>,
    pub study_enrollments: Vec<StudyEnrollment>,
}

pub(crate) fn preferences(workspace: &Value) -> Result<Preferences, ScheduleError> {
    let settings = &workspace["settings"];
    let text = |name: &str, fallback: &str| {
        settings[name]
            .as_str()
            .filter(|value| !value.is_empty())
            .unwrap_or(fallback)
            .to_owned()
    };
    let notifications = &settings["notifications"];
    let resolved = notification_preferences(notifications);
    let minutes = |value: i64| u32::try_from(value).unwrap_or_default();
    Ok(Preferences {
        locale: text("locale", "en"),
        content_language: text("contentLanguage", "auto"),
        theme: text("theme", "warm"),
        sync_conflicts: text("syncConflicts", "latest"),
        maps_app: text("mapsApp", "apple"),
        campus_map_room_view: text("campusMapRoomView", "flat"),
        lms_bilingual_filter: settings["lmsBilingualFilter"].as_bool() == Some(true),
        app_update_checks: settings["appUpdateChecks"].as_bool() != Some(false),
        department_id: settings["departmentId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned),
        allow_cellular: settings
            .pointer("/subscriptionRefresh/allowCellular")
            .and_then(Value::as_bool)
            == Some(true),
        notifications: NotificationChoices {
            classes: resolved.classes,
            class_lead_minutes: minutes(resolved.class_lead_minutes),
            exams: resolved.exams,
            exam_lead_minutes: minutes(resolved.exam_lead_minutes),
            quizzes: resolved.quizzes,
            assignments: resolved.assignments,
            assignment_lead_minutes: assignment_lead_minutes(notifications)?
                .into_iter()
                .map(minutes)
                .collect(),
            local_permission: notifications["localPermission"]
                .as_str()
                .unwrap_or("default")
                .to_owned(),
        },
        reminder_lead_options: reminder_lead_options(notifications)?,
        site_styles: presets::SITES
            .into_iter()
            .map(|site| SiteStyle {
                site,
                on: presets::settings_key(site)
                    .and_then(|key| settings.pointer(&format!("/siteConsents/{key}"))?.as_bool())
                    == Some(true),
                edited: ["css", "js"]
                    .iter()
                    .any(|field| !own_site_text(settings, site, field).text.is_empty()),
            })
            .collect(),
    })
}

/// The person's `css` or `js` for `site`, brought up to the app's.
fn own_site_text(settings: &Value, site: SchoolSite, field: &str) -> crate::merge::MergedText {
    let own = presets::settings_key(site)
        .and_then(|key| settings.pointer(&format!("/customization/sites/{key}/{field}")))
        .unwrap_or(&Value::Null);
    let preset = presets::of_site(site).map_or("", |preset| match field {
        "css" => preset.css,
        _ => preset.js,
    });
    presets::updated(own, preset)
}

pub(crate) fn site_style_source(
    workspace: &Value,
    site: SchoolSite,
) -> Result<SiteStyleSource, ScheduleError> {
    let preset = presets::of_site(site)
        .ok_or_else(|| ScheduleError::InvalidInput("the app has no look for this site".into()))?;
    let part = |field: &str, preset: &str| {
        let mut own = own_site_text(&workspace["settings"], site, field);
        if own.text.is_empty() {
            own.text = preset.to_owned();
        }
        own
    };
    let (css, js) = (part("css", preset.css), part("js", preset.js));
    Ok(SiteStyleSource {
        kept: u32::try_from(css.conflicts + js.conflicts).unwrap_or(u32::MAX),
        css: css.text,
        js: js.text,
    })
}

pub(crate) fn study_profile(workspace: &Value) -> Result<StudyProfileView, ScheduleError> {
    let profile = &workspace["academicProfile"];
    Ok(StudyProfileView {
        admission_year: profile["admissionYear"]
            .as_i64()
            .and_then(|year| i32::try_from(year).ok()),
        study_enrollments: serde_json::from_value(
            profile
                .get("studyEnrollments")
                .cloned()
                .unwrap_or_else(|| json!([])),
        )
        .map_err(|error| {
            ScheduleError::InvalidInput(format!("study stages are invalid: {error}"))
        })?,
    })
}
