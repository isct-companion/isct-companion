//! The workspace a first launch starts with, and what the stored settings make of
//! it.
use crate::error::RuleError;
use crate::workspace::contracts::{Settings, Workspace};
use crate::workspace::dates::Term;
use crate::workspace::notifications::{
    DEFAULT_ASSIGNMENT_LEADS, DEFAULT_CLASS_LEAD_MINUTES, DEFAULT_EXAM_LEAD_MINUTES,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

/// The same first-launch workspace the store starts from and previews show.
pub fn initial_workspace(date: chrono::NaiveDate, device_id: &str) -> Result<Workspace, RuleError> {
    checked(&initial_document(date, device_id))
}

/// It as the JSON its settings are stored in.
pub fn initial_document(date: chrono::NaiveDate, device_id: &str) -> Value {
    let term = Term::by_month(date).to_string();
    json!({
        "schemaVersion": 3,
        "deviceId": device_id,
        "selectedTerm": term,
        "currentTerm": term,
        "terms": [term],
        "courses": [],
        "memberships": [],
        "assignments": [],
        "materials": [],
        "events": [],
        "planItems": [],
        "exceptions": [],
        "intensiveSchedules": [],
        "academicCalendar": [],
        "gpaSummary": [],
        "departments": [],
        "recommendedCourses": [],
        "importantDates": [],
        "classSchedules": [],
        "scheduleOverrides": [],
        "sessionRecords": [],
        "subscriptions": [],
        "scheduledTasks": [],
        "settings": initial_settings(),
        "academicProfile": {"name": "Personal program", "gradePath": [], "years": []},
        "importStatus": {"school": "not-configured"},
        "syncStatus": {
            "state": "needs-configuration",
            "message": "Cloud sync is off."
        }
    })
}

/// The settings before anything is chosen, as they are stored.
pub fn initial_settings() -> Value {
    let site_text = json!({"text": "", "base": ""});
    let site = json!({"css": site_text, "js": site_text});
    json!({
        "appearance": "system",
        "agentAccess": {"enabled": false, "lmsWrites": false},
        "density": "comfortable",
        "locale": "en",
        "notifications": {
            "classes": true,
            "classLeadMinutes": DEFAULT_CLASS_LEAD_MINUTES,
            "exams": true,
            "examLeadMinutes": DEFAULT_EXAM_LEAD_MINUTES,
            "quizzes": true,
            "assignments": true,
            "assignmentLeadMinutes": DEFAULT_ASSIGNMENT_LEADS,
            "localPermission": "default"
        },
        "cloud": {
            "provider": "none",
            "clientId": "",
            "redirectUri": "http://127.0.0.1:42813/oauth/callback"
        },
        "customization": {
            "background": "",
            "sites": {
                "lms": site,
                "kyomu": site,
                "sciencePortal": site,
                "tokyoPortal": site,
                "tsubame": site,
                "syllabus": site
            },
            "hooks": []
        },
        "restoreSchoolPage": false,
        "showGrades": false,
        "siteConsents": {
            "lms": false,
            "kyomu": false,
            "sciencePortal": false,
            "tokyoPortal": false,
            "tsubame": false,
            "syllabus": false
        },
        "subscriptionRefresh": {"frequency": "daily", "allowCellular": false}
    })
}

impl Workspace {
    /// The settings, the profile and the terms, without any record.
    pub(crate) fn without_records(&self) -> Self {
        Self {
            schema_version: self.schema_version,
            device_id: self.device_id.clone(),
            selected_term: self.selected_term.clone(),
            current_term: self.current_term.clone(),
            terms: self.terms.clone(),
            courses: Vec::new(),
            memberships: Vec::new(),
            assignments: Vec::new(),
            materials: Vec::new(),
            events: Vec::new(),
            plan_items: Vec::new(),
            exceptions: Vec::new(),
            intensive_schedules: Vec::new(),
            academic_calendar: Vec::new(),
            gpa_summary: Vec::new(),
            departments: Vec::new(),
            recommended_courses: Vec::new(),
            important_dates: Vec::new(),
            class_schedules: Vec::new(),
            class_groups: self.class_groups.clone(),
            schedule_overrides: Vec::new(),
            session_records: Vec::new(),
            subscriptions: Vec::new(),
            scheduled_tasks: Vec::new(),
            settings: self.settings.clone(),
            academic_profile: self.academic_profile.clone(),
            logs: self.logs.clone(),
            import_status: self.import_status.clone(),
            sync_status: self.sync_status.clone(),
            registrations: Vec::new(),
            grades: Vec::new(),
            lms_courses: Vec::new(),
            recent_seen: None,
        }
    }
}

/// The document as its type, refused where a value is not of its type: what a
/// write must leave behind.
pub fn checked(document: &Value) -> Result<Workspace, RuleError> {
    use serde::Deserialize;
    Workspace::deserialize(document)
        .map_err(|error| format!("workspace validation failed: {error}").into())
}

/// The document as its type. A value of another shape, which another version may
/// have stored, keeps what `initial` has there: it must not take the rest of the
/// workspace with it.
pub fn readable(document: &Value, initial: Workspace) -> Workspace {
    if let Ok(workspace) = checked(document) {
        return workspace;
    }
    fn field<T: DeserializeOwned>(document: &Value, name: &str) -> Option<T> {
        T::deserialize(document.get(name)?).ok()
    }
    Workspace {
        device_id: field(document, "deviceId").unwrap_or(initial.device_id),
        selected_term: field(document, "selectedTerm").unwrap_or(initial.selected_term),
        terms: field(document, "terms").or(initial.terms),
        class_groups: field(document, "classGroups"),
        settings: field(document, "settings")
            .or_else(|| readable_settings(document.get("settings")?))
            .unwrap_or(initial.settings),
        academic_profile: field(document, "academicProfile").unwrap_or(initial.academic_profile),
        logs: field(document, "logs"),
        import_status: field(document, "importStatus").unwrap_or(initial.import_status),
        sync_status: field(document, "syncStatus").unwrap_or(initial.sync_status),
        recent_seen: field(document, "recentSeen"),
        ..initial
    }
}

/// The settings with each stored value the type can hold.
fn readable_settings(stored: &Value) -> Option<Settings> {
    use serde::Deserialize;
    fn take(settings: &mut Value, path: &str, stored: &Value) {
        let kept = settings.clone();
        if let Some(place) = settings.pointer_mut(path) {
            *place = stored.clone();
        }
        if Settings::deserialize(&*settings).is_ok() {
            return;
        }
        *settings = kept;
        for (name, value) in stored.as_object().into_iter().flatten() {
            let path = format!("{path}/{name}");
            if settings.pointer(&path).is_none() {
                crate::workspace::settings::set_at(settings, &path, Value::Null);
            }
            take(settings, &path, value);
        }
    }
    let mut settings = initial_settings();
    take(&mut settings, "", stored);
    Settings::deserialize(settings).ok()
}
