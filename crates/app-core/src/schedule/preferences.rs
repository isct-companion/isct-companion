//! The settings a phone shows and changes, as typed values: the
//! `Preferences` query and the `SetPreference` intent. The desktop's settings
//! forms edit the whole `Settings` contract (`WorkspaceIntent::UpdateSettings`);
//! the phones read and set these fields only (slotledger ezxjfn).
use super::{
    assignment_lead_minutes, notification_preferences, reminder_lead_options, ReminderLeadOptions,
    ScheduleError,
};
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
    pub maps_app: String,
    pub campus_map_room_view: String,
    pub lms_bilingual_filter: bool,
    pub app_update_checks: bool,
    pub department_id: Option<String>,
    /// Reference data may update on cellular data.
    pub allow_cellular: bool,
    pub notifications: NotificationChoices,
    pub reminder_lead_options: ReminderLeadOptions,
    /// Experimental (slotledger `hwaekz`): the person's CSS and script for
    /// each kind of school page, and whether this device applies them.
    pub site_styles: Vec<SiteStyle>,
}

/// A kind of school page the person can restyle (`StyledSite::of`).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum StyledSite {
    Portal,
    Lms,
    Syllabus,
}

impl StyledSite {
    pub(crate) const ALL: [Self; 3] = [Self::Portal, Self::Lms, Self::Syllabus];

    /// Which kind a school site's pages are: the LMS and the syllabus each
    /// their own, every other school site the portals'.
    pub fn of(site: crate::lifecycle::SchoolSite) -> Self {
        use crate::lifecycle::SchoolSite::*;
        match site {
            ScienceLms => Self::Lms,
            Syllabus => Self::Syllabus,
            _ => Self::Portal,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Portal => "portal",
            Self::Lms => "lms",
            Self::Syllabus => "syllabus",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SiteStyle {
    pub site: StyledSite,
    /// This device applies them; off by default.
    pub on: bool,
    pub css: String,
    pub js: String,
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
    /// Whether this device applies the person's CSS and script to a kind of
    /// school page (experimental, off by default).
    SiteStylesOn {
        site: StyledSite,
        on: bool,
    },
    /// The person's CSS and script for a kind of school page.
    SiteStyles {
        site: StyledSite,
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
            Self::SiteStylesOn { site, on } => json!({ "siteConsents": { site.key(): on } }),
            Self::SiteStyles { site, css, js } => {
                json!({ "customization": { "sites": { site.key(): { "css": css, "js": js } } } })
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
        site_styles: StyledSite::ALL
            .into_iter()
            .map(|site| {
                let custom = settings.pointer(&format!("/customization/sites/{}", site.key()));
                let text = |field: &str| {
                    custom
                        .and_then(|custom| custom[field].as_str())
                        .unwrap_or_default()
                        .to_owned()
                };
                SiteStyle {
                    site,
                    on: settings
                        .pointer(&format!("/siteConsents/{}", site.key()))
                        .and_then(Value::as_bool)
                        == Some(true),
                    css: text("css"),
                    js: text("js"),
                }
            })
            .collect(),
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
