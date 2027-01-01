//! The settings, as every shell reads them, and the limits of a few.
use super::SyncMeta;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

contract!(AgentAccess {
    pub enabled: bool,
    /// "Allow AI agents to write to LMS"; absent reads as off.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub lms_writes: Option<bool>,
});

contract!(Notifications {
    /// Resolved by Core (`workspace::notifications::resolve`); every field is
    /// present in the workspace a shell reads.
    pub classes: bool, pub assignments: bool,
    pub exams: bool,
    /// Quizzes count as exams on Today and in exam reminders.
    pub quizzes: bool,
    pub exam_lead_minutes: u32,
    pub class_lead_minutes: u32,
    pub assignment_lead_minutes: Vec<u32>,
    #[cfg_attr(feature = "ts", ts(type = "NotificationPermission"))] pub local_permission: String,
});

contract!(CloudSettings {
    #[cfg_attr(feature = "ts", ts(type = "\"none\" | \"google-drive\" | \"icloud\""))] pub provider: String,
    pub client_id: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub redirect_uri: Option<String>,
});

contract!(SubscriptionRefreshSettings {
    #[cfg_attr(feature = "ts", ts(type = "\"daily\""))] pub frequency: String,
    pub allow_cellular: bool,
});

contract!(SiteText {
    /// What the person saved in the place of the app's look for the site
    /// (`school_browser::presets`); empty keeps the app's.
    pub text: String,
    /// The app's own it was written from, which tells the person's changes
    /// from a later version of it.
    pub base: String,
});

contract!(SiteCustomization { pub css: SiteText, pub js: SiteText, });

contract!(SiteCustomizations {
    pub lms: SiteCustomization, pub kyomu: SiteCustomization, pub science_portal: SiteCustomization,
    pub tokyo_portal: SiteCustomization, pub tsubame: SiteCustomization, pub syllabus: SiteCustomization,
});

contract!(CustomizationHook { pub id: String, pub name: String, pub action: String, pub schedule: String, pub script: String, pub enabled: bool, });

contract!(Customization {
    pub background: String, pub sites: SiteCustomizations, pub hooks: Vec<CustomizationHook>,
});

contract!(SiteConsents {
    pub lms: bool, pub kyomu: bool, pub science_portal: bool,
    pub tokyo_portal: bool, pub tsubame: bool, pub syllabus: bool,
});

contract!(Settings {
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub department_id: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub lms_bilingual_filter: Option<bool>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub auto_download_limit_mb: Option<u32>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub auto_clean_days: Option<u32>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub agent_access: Option<AgentAccess>,
    #[cfg_attr(feature = "ts", ts(type = "\"system\" | \"light\" | \"dark\""))] pub appearance: String,
    /// The background theme: neutrals only; absent reads as `warm`.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"warm\" | \"cool\" | \"paper\" | \"mist\" | \"moss\""))] pub theme: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "\"comfortable\" | \"compact\""))] pub density: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"small\" | \"medium\" | \"large\""))] pub text_size: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub automatic_app_updates: Option<bool>,
    /// Whether this device looks for a newer version on its own and offers
    /// it; absent reads as on (`app_updates::update_checks`).
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub app_update_checks: Option<bool>,
    /// The release the person chose to skip: not offered again, a newer one is.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub skipped_app_version: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub restore_school_page: Option<bool>,
    /// What closing the desktop window does; absent reads as `ask`.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"ask\" | \"quit\" | \"background\""))] pub close_window: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub show_grades: Option<bool>,
    /// Whether this device connects the campus VPN when something uses the
    /// campus network (desktop only); absent reads as off.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub campus_vpn_on_demand: Option<bool>,
    /// Publisher sites this device sends through the campus VPN, for the
    /// papers the library subscribes to (desktop only); absent reads as
    /// `vpn::DEFAULT_PUBLISHERS`.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub campus_vpn_publishers: Option<Vec<String>>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub site_consents: Option<SiteConsents>,
    #[cfg_attr(feature = "ts", ts(type = "\"en\" | \"ja\" | \"zh\""))] pub locale: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"auto\" | \"ja\" | \"en\""))] pub content_language: Option<String>,
    /// Which maps app the campus map's "Open in Maps" links open in; absent
    /// reads as `apple`. Per device: what is installed differs.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"apple\" | \"google\""))] pub maps_app: Option<String>,
    /// How a room picked by name (a course's room, a search result) opens
    /// on the campus map: the flat floor or the building overview; absent
    /// reads as `flat`. Follows the user to every phone.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"flat\" | \"overview\""))] pub campus_map_room_view: Option<String>,
    pub notifications: Notifications, pub cloud: CloudSettings,
    pub subscription_refresh: SubscriptionRefreshSettings,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub customization: Option<Customization>,
    /// When the user acknowledged the one-time notice on data accuracy.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub data_notice_acknowledged_at: Option<String>,
    /// Whether this desktop has said once, on closing its window, that the
    /// app keeps running in the tray or the Dock.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub background_notice_shown: Option<bool>,
});

// Nothing runs or shows these. The rows stay readable because stores and
// devices of earlier versions hold them.
contract!(ScheduledTask {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub name: String, #[cfg_attr(feature = "ts", ts(type = "\"school-refresh\" | \"lms-refresh\" | \"reference-refresh\" | \"export\" | \"hook\""))] pub action: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub hook_id: Option<String>, pub schedule: String, pub enabled: bool,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub last_occurrence_at: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub last_run_at: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub last_result: Option<String>,
});

contract!(IntegerPolicy { pub default: u32, pub min: u32, pub max: u32, });

contract!(CourseFilePolicy { pub auto_download_limit_mb: IntegerPolicy, pub retention_days: IntegerPolicy, });

pub fn course_file_policy() -> CourseFilePolicy {
    CourseFilePolicy {
        auto_download_limit_mb: IntegerPolicy { default: 20, min: 1, max: 1024 },
        retention_days: IntegerPolicy { default: 30, min: 1, max: 3650 },
    }
}
