//! The stored records a page edits, as the `Records` query answers them: only
//! the fields asked for, and those every answer carries.
use crate::error::RuleError;
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::contracts::Workspace;
use crate::workspace::notifications::reminder_lead_options;
use crate::workspace::rows::{self, shell_json, Stored};
use crate::workspace::versions::canonical_numbers;
use serde::Serialize;
use serde_json::{Map, Value};

/// Fields every `Records` answer carries.
pub(crate) const ALWAYS_RECORDS: [&str; 6] = [
    "settings",
    "academicProfile",
    "deviceId",
    "selectedTerm",
    "currentTerm",
    "terms",
];

pub(crate) fn records(
    workspace: &Workspace,
    school: &SchoolReads,
    fields: &[String],
) -> Result<Value, RuleError> {
    let mut records = Map::new();
    for field in fields.iter().map(String::as_str).chain(ALWAYS_RECORDS) {
        if let Some(shown) = record_field(workspace, school, field)? {
            records.insert(field.to_owned(), shown);
        }
    }
    let leads = reminder_lead_options(&workspace.settings.notifications);
    records.insert("reminderLeadOptions".into(), serde_json::to_value(leads)?);
    Ok(Value::Object(records))
}

/// The field `name` of a `Records` answer, none for one there is not. Core
/// computes with deleted rows; no page shows one.
fn record_field(
    workspace: &Workspace,
    school: &SchoolReads,
    name: &str,
) -> Result<Option<Value>, RuleError> {
    fn shown<T: Stored + Serialize>(rows: &[T]) -> Result<Value, RuleError> {
        rows::visible(rows).map(shell_json).collect()
    }
    /// The school's records, whose fields without a value are `null`.
    fn listed<T: Stored + Serialize>(rows: &[T]) -> Result<Value, RuleError> {
        let mut rows = serde_json::to_value(rows::visible(rows).collect::<Vec<_>>())?;
        canonical_numbers(&mut rows);
        Ok(rows)
    }
    Ok(Some(match name {
        "schemaVersion" => workspace.schema_version.into(),
        "deviceId" => workspace.device_id.as_str().into(),
        "selectedTerm" => workspace.selected_term.as_str().into(),
        "currentTerm" => workspace.current_term.as_str().into(),
        "terms" => serde_json::to_value(workspace.terms.iter().flatten().collect::<Vec<_>>())?,
        "settings" => shell_json(&workspace.settings)?,
        "academicProfile" => shell_json(&workspace.academic_profile)?,
        "importStatus" => shell_json(&workspace.import_status)?,
        "syncStatus" => shell_json(&workspace.sync_status)?,
        "classGroups" => return workspace.class_groups.as_ref().map(shell_json).transpose(),
        "recentSeen" => return workspace.recent_seen.as_ref().map(shell_json).transpose(),
        "logs" => return workspace.logs.as_ref().map(shell_json).transpose(),
        "courses" => shown(&workspace.courses)?,
        "memberships" => shown(&workspace.memberships)?,
        "assignments" => shown(&workspace.assignments)?,
        "materials" => shown(&workspace.materials)?,
        "events" => shown(&workspace.events)?,
        "planItems" => shown(&workspace.plan_items)?,
        "exceptions" => shown(&workspace.exceptions)?,
        "intensiveSchedules" => shown(&workspace.intensive_schedules)?,
        "academicCalendar" => shown(&workspace.academic_calendar)?,
        "gpaSummary" => shown(&workspace.gpa_summary)?,
        "departments" => shown(&workspace.departments)?,
        "recommendedCourses" => shown(&workspace.recommended_courses)?,
        "importantDates" => shown(&workspace.important_dates)?,
        "classSchedules" => shown(&workspace.class_schedules)?,
        "scheduleOverrides" => shown(&workspace.schedule_overrides)?,
        "sessionRecords" => shown(&workspace.session_records)?,
        "subscriptions" => shown(&workspace.subscriptions)?,
        "scheduledTasks" => shown(&workspace.scheduled_tasks)?,
        "registrations" => listed(&workspace.registrations)?,
        "grades" => listed(&workspace.grades)?,
        "lmsCourses" => listed(&workspace.lms_courses)?,
        "freshness" => serde_json::to_value(&school.freshness.freshness)?,
        "pageAvailability" => serde_json::to_value(&school.freshness.page_availability)?,
        _ => return Ok(None),
    }))
}
