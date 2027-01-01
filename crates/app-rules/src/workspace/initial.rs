//! The workspace a first launch starts with, and what the stored settings make of
//! it.
use crate::error::RuleError;
use crate::workspace::contracts::{AcademicProfile, Workspace};
use crate::workspace::dates::Term;
use crate::workspace::notifications::{
    DEFAULT_ASSIGNMENT_LEADS, DEFAULT_CLASS_LEAD_MINUTES, DEFAULT_EXAM_LEAD_MINUTES,
};
use crate::workspace::periods::validate_teaching_periods;
use crate::workspace::settings::set_at;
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
        "academicProfile": initial_profile(),
        "importStatus": {"school": "not-configured"},
        "syncStatus": {
            "state": "needs-configuration",
            "message": "Cloud sync is off."
        }
    })
}

fn initial_profile() -> Value {
    json!({"name": "Personal program", "gradePath": [], "years": []})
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
        class_groups: document
            .get("classGroups")
            .filter(|stored| stored.is_object())
            .and_then(|stored| readable_part(json!({}), stored)),
        settings: document
            .get("settings")
            .and_then(|stored| readable_part(initial_settings(), stored))
            .unwrap_or(initial.settings),
        academic_profile: document
            .get("academicProfile")
            .and_then(readable_profile)
            .unwrap_or(initial.academic_profile),
        logs: field(document, "logs"),
        import_status: field(document, "importStatus").unwrap_or(initial.import_status),
        sync_status: field(document, "syncStatus").unwrap_or(initial.sync_status),
        recent_seen: field(document, "recentSeen"),
        ..initial
    }
}

/// A table of class times counts whole or not at all: without the period that
/// cannot be read there would be no timetable.
pub(crate) fn readable_profile(stored: &Value) -> Option<AcademicProfile> {
    let mut profile: AcademicProfile = readable_part(initial_profile(), stored)?;
    profile
        .teaching_periods
        .take_if(|table| validate_teaching_periods(table).is_err());
    Some(profile)
}

/// `stored` over `initial`, without the values its type cannot hold: one field or
/// one item of a list that another version wrote does not take the rest with it.
fn readable_part<T: DeserializeOwned>(initial: Value, stored: &Value) -> Option<T> {
    let mut part = initial;
    for (name, value) in stored.as_object().into_iter().flatten() {
        put_readable::<T>(&mut part, &format!("/{name}"), value);
    }
    T::deserialize(part).ok()
}

/// Puts `stored` at `path` of `part`, or as much of it as `T` can hold there.
fn put_readable<T: DeserializeOwned>(part: &mut Value, path: &str, stored: &Value) {
    let put = |part: &mut Value, value: Value| {
        let before = part.clone();
        set_at(part, path, value);
        let readable = T::deserialize(&*part).is_ok();
        if !readable {
            *part = before;
        }
        readable
    };
    if put(part, stored.clone()) {
        return;
    }
    match stored {
        Value::Object(fields) => {
            for (name, value) in fields {
                put_readable::<T>(part, &format!("{path}/{name}"), value);
            }
        }
        Value::Array(items) => {
            let mut readable = Vec::new();
            for item in items {
                readable.push(item.clone());
                if !put(part, Value::Array(readable.clone())) {
                    readable.pop();
                }
            }
        }
        _ => {}
    }
}
