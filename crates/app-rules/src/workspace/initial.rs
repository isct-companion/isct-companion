//! The workspace a first launch starts with.
use crate::error::RuleError;
use crate::workspace::contracts;
use crate::workspace::dates::Term;
use crate::workspace::notifications::{
    DEFAULT_ASSIGNMENT_LEADS, DEFAULT_CLASS_LEAD_MINUTES, DEFAULT_EXAM_LEAD_MINUTES,
};
use crate::workspace::records::{merge_object, normalize_optional_nulls};
use serde_json::{json, Value};

/// Build the same first-launch workspace used by persistence and preview fixtures.
pub fn initial_workspace(
    date: chrono::NaiveDate,
    device_id: &str,
    updated_at: &str,
) -> Result<Value, RuleError> {
    let mut workspace = initial_workspace_value(date, device_id, updated_at);
    let _: contracts::Workspace = serde_json::from_value(workspace.clone())
        .map_err(|error| RuleError::InvalidInput(format!("invalid initial workspace: {error}")))?;
    normalize_optional_nulls(&mut workspace);
    Ok(workspace)
}

/// The same without the checks: what a store starts from before it reads its
/// own records.
pub fn initial_workspace_value(
    date: chrono::NaiveDate,
    device_id: &str,
    updated_at: &str,
) -> Value {
    let term = Term::by_month(date).to_string();
    let site_text = json!({"text": "", "base": ""});
    let mut workspace = json!({
        "schemaVersion": 3,
        "deviceId": device_id,
        "selectedTerm": term,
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
        "scheduleOverrides": [],
        "sessionRecords": [],
        "subscriptions": [],
        "scheduledTasks": [],
        "settings": {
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
                    "lms": {"css": site_text, "js": site_text},
                    "kyomu": {"css": site_text, "js": site_text},
                    "sciencePortal": {"css": site_text, "js": site_text},
                    "tokyoPortal": {"css": site_text, "js": site_text},
                    "tsubame": {"css": site_text, "js": site_text},
                    "syllabus": {"css": site_text, "js": site_text}
                },
                "hooks": []
            }
        },
        "academicProfile": {"name": "Personal program", "gradePath": [], "years": []},
        "importStatus": {"school": "not-configured"},
        "syncStatus": {
            "state": "needs-configuration",
            "message": "Cloud sync is off."
        }
    });
    workspace["currentTerm"] = Value::String(term);
    workspace["classSchedules"] = json!([]);
    merge_object(
        &mut workspace["settings"],
        json!({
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
        }),
    );
    for task in workspace["scheduledTasks"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        task["updatedAt"] = json!(updated_at);
    }
    workspace
}
