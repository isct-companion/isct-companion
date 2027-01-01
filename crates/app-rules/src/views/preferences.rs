//! The settings a phone shows and changes, as typed values: the
//! `Preferences` query and the `SetPreference` intent. The desktop's settings
//! forms edit the whole `Settings` contract (`WorkspaceIntent::UpdateSettings`);
//! the phones read and set these fields only (slotledger ezxjfn).
use crate::error::RuleError;
use crate::school::site::SchoolSite;
use crate::school::styles;
use crate::text::merge::{lf, MergedText};
use crate::workspace::contracts::{
    Settings, SiteConsents, SiteCustomization, SiteCustomizations, SiteText, Workspace,
};
use crate::workspace::notifications::{reminder_lead_options, ReminderLeadOptions};
use crate::workspace::study_profile::StudyEnrollment;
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
    /// The school sites whose pages the app can restyle.
    pub site_styles: Vec<SiteStyle>,
}

/// A school site the app has a look for (`school::styles`).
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
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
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
    /// clears its field (`workspace::settings`).
    pub fn patch(&self) -> Value {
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
            Self::SiteStylesOn { site, on } => match styles::settings_key(*site) {
                Some(key) => json!({ "siteConsents": { key: on } }),
                None => json!({}),
            },
            Self::AllSiteStylesOn { on } => {
                let consents: serde_json::Map<String, Value> = styles::SITES
                    .into_iter()
                    .filter_map(styles::settings_key)
                    .map(|key| (key.to_owned(), json!(on)))
                    .collect();
                json!({ "siteConsents": consents })
            }
            Self::SiteStyles { site, css, js } => {
                let (Some(key), Some(preset)) =
                    (styles::settings_key(*site), styles::of_site(*site))
                else {
                    return json!({});
                };
                // The app's own text saved unchanged on any system is no edit.
                let own = |text: &str, preset: &str| {
                    let [text, preset] = [text, preset].map(lf);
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

pub fn preferences(workspace: &Workspace) -> Preferences {
    let settings = &workspace.settings;
    let chosen = |value: Option<&String>, fallback: &str| {
        let value = value.filter(|value| !value.is_empty());
        value.map_or_else(|| fallback.to_owned(), String::clone)
    };
    let notifications = &settings.notifications;
    let department = settings.department_id.clone();
    Preferences {
        locale: chosen(Some(&settings.locale), "en"),
        content_language: chosen(settings.content_language.as_ref(), "auto"),
        theme: chosen(settings.theme.as_ref(), "warm"),
        maps_app: chosen(settings.maps_app.as_ref(), "apple"),
        campus_map_room_view: chosen(settings.campus_map_room_view.as_ref(), "flat"),
        lms_bilingual_filter: settings.lms_bilingual_filter == Some(true),
        app_update_checks: settings.app_update_checks != Some(false),
        department_id: department.filter(|id| !id.is_empty()),
        allow_cellular: settings.subscription_refresh.allow_cellular,
        notifications: NotificationChoices {
            classes: notifications.classes,
            class_lead_minutes: notifications.class_lead_minutes,
            exams: notifications.exams,
            exam_lead_minutes: notifications.exam_lead_minutes,
            quizzes: notifications.quizzes,
            assignments: notifications.assignments,
            assignment_lead_minutes: notifications.assignment_lead_minutes.clone(),
            local_permission: notifications.local_permission.clone(),
        },
        reminder_lead_options: reminder_lead_options(notifications),
        site_styles: styles::SITES
            .into_iter()
            .map(|site| {
                let (css, js) = own_site_texts(settings, site);
                SiteStyle {
                    site,
                    on: settings
                        .site_consents
                        .as_ref()
                        .is_some_and(|on| on.of(site)),
                    edited: !css.text.is_empty() || !js.text.is_empty(),
                }
            })
            .collect(),
    }
}

impl SiteConsents {
    fn of(&self, site: SchoolSite) -> bool {
        match site {
            SchoolSite::ScienceLms => self.lms,
            SchoolSite::Kyomu => self.kyomu,
            SchoolSite::SciencePortal => self.science_portal,
            SchoolSite::TokyoPortal => self.tokyo_portal,
            SchoolSite::Tsubame => self.tsubame,
            SchoolSite::Syllabus => self.syllabus,
            SchoolSite::TokyoMail | SchoolSite::Library | SchoolSite::StudyGuide => false,
        }
    }
}

impl SiteCustomizations {
    fn of(&self, site: SchoolSite) -> Option<&SiteCustomization> {
        match site {
            SchoolSite::ScienceLms => Some(&self.lms),
            SchoolSite::Kyomu => Some(&self.kyomu),
            SchoolSite::SciencePortal => Some(&self.science_portal),
            SchoolSite::TokyoPortal => Some(&self.tokyo_portal),
            SchoolSite::Tsubame => Some(&self.tsubame),
            SchoolSite::Syllabus => Some(&self.syllabus),
            SchoolSite::TokyoMail | SchoolSite::Library | SchoolSite::StudyGuide => None,
        }
    }
}

/// The person's CSS and script for `site`, brought up to the app's.
fn own_site_texts(settings: &Settings, site: SchoolSite) -> (MergedText, MergedText) {
    let own = settings.customization.as_ref();
    let own = own.and_then(|own| own.sites.of(site));
    let preset = styles::of_site(site);
    let updated = |own: Option<&SiteText>, preset: Option<&'static str>| {
        let (text, base) = own.map_or(("", ""), |own| (&own.text, &own.base));
        styles::updated(text, base, preset.unwrap_or_default())
    };
    (
        updated(own.map(|own| &own.css), preset.map(|preset| preset.css)),
        updated(own.map(|own| &own.js), preset.map(|preset| preset.js)),
    )
}

pub fn site_style_source(
    workspace: &Workspace,
    site: SchoolSite,
) -> Result<SiteStyleSource, RuleError> {
    let preset = styles::of_site(site)
        .ok_or_else(|| RuleError::InvalidInput("the app has no look for this site".into()))?;
    let shown = |mut own: MergedText, preset: &str| {
        if own.text.is_empty() {
            own.text = preset.to_owned();
        }
        own
    };
    let (css, js) = own_site_texts(&workspace.settings, site);
    let (css, js) = (shown(css, preset.css), shown(js, preset.js));
    Ok(SiteStyleSource {
        kept: u32::try_from(css.conflicts + js.conflicts).unwrap_or(u32::MAX),
        css: css.text,
        js: js.text,
    })
}

pub(crate) fn study_profile(workspace: &Workspace) -> StudyProfileView {
    let profile = &workspace.academic_profile;
    StudyProfileView {
        admission_year: profile.admission_year,
        study_enrollments: profile.study_enrollments.clone().unwrap_or_default(),
    }
}
