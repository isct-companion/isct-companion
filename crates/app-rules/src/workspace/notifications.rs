//! The reminder switches and times in `settings.notifications`: their defaults,
//! what may be chosen, and the one resolved value of each.
use crate::error::RuleError;
use serde::Serialize;
use serde_json::{json, Value};
#[cfg(feature = "ts")]
use ts_rs::TS;

pub(crate) const DEFAULT_ASSIGNMENT_LEADS: [i64; 2] = [1440, 60];

pub(crate) const DEFAULT_CLASS_LEAD_MINUTES: i64 = 10;

pub(crate) const DEFAULT_EXAM_LEAD_MINUTES: i64 = 60;

const CLASS_LEAD_PRESETS: [u32; 4] = [5, 10, 15, 30];

const EXAM_LEAD_PRESETS: [u32; 5] = [10, 30, 60, 1440, 2880];

const ASSIGNMENT_LEAD_PRESETS: [u32; 10] = [15, 30, 60, 180, 360, 720, 1440, 2880, 4320, 10080];

const MIN_ASSIGNMENT_LEADS: u32 = 1;

const MAX_ASSIGNMENT_LEADS: u32 = 8;

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReminderLeadOptions {
    pub classes: Vec<u32>,
    pub exams: Vec<u32>,
    pub assignments: AssignmentLeadOptions,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AssignmentLeadOptions {
    pub presets: Vec<u32>,
    pub min_selected: u32,
    pub max_selected: u32,
}

pub fn reminder_lead_options(settings: &Value) -> Result<ReminderLeadOptions, RuleError> {
    let preferences = notification_preferences(settings);
    let mut exams = EXAM_LEAD_PRESETS.to_vec();
    exams.push(preferences.exam_lead_minutes as u32);
    exams.sort_unstable();
    exams.dedup();

    let mut assignments = ASSIGNMENT_LEAD_PRESETS.to_vec();
    assignments.extend(
        assignment_lead_minutes(settings)?
            .into_iter()
            .map(|lead| lead as u32),
    );
    assignments.sort_unstable_by(|a, b| b.cmp(a));
    assignments.dedup();

    Ok(ReminderLeadOptions {
        classes: CLASS_LEAD_PRESETS.to_vec(),
        exams,
        assignments: AssignmentLeadOptions {
            presets: assignments,
            min_selected: MIN_ASSIGNMENT_LEADS,
            max_selected: MAX_ASSIGNMENT_LEADS,
        },
    })
}

/// The reminder switches and times in `settings.notifications`, each with its
/// one default. The workspace projection writes these back, so every shell
/// reads plain values.
pub(crate) struct NotificationPreferences {
    pub classes: bool,
    pub class_lead_minutes: i64,
    pub exams: bool,
    pub exam_lead_minutes: i64,
    /// Quizzes count as exams on Today and in exam reminders.
    pub quizzes: bool,
    pub assignments: bool,
}

pub(crate) fn notification_preferences(notifications: &Value) -> NotificationPreferences {
    let flag = |name: &str| notifications.get(name).and_then(Value::as_bool);
    let minutes = |name: &str| notifications.get(name).and_then(Value::as_i64);
    // Every reminder is on by default (`workspace::initial`).
    NotificationPreferences {
        classes: flag("classes").unwrap_or(true),
        class_lead_minutes: minutes("classLeadMinutes").unwrap_or(DEFAULT_CLASS_LEAD_MINUTES),
        exams: flag("exams").unwrap_or(true),
        exam_lead_minutes: minutes("examLeadMinutes").unwrap_or(DEFAULT_EXAM_LEAD_MINUTES),
        quizzes: flag("quizzes").unwrap_or(true),
        assignments: flag("assignments").unwrap_or(true),
    }
}

pub(crate) fn assignment_lead_minutes(settings: &Value) -> Result<Vec<i64>, RuleError> {
    let Some(value) = settings
        .get("assignmentLeadMinutes")
        .filter(|value| !value.is_null())
    else {
        return Ok(DEFAULT_ASSIGNMENT_LEADS.to_vec());
    };
    let invalid = || {
        RuleError::InvalidInput(format!("Choose {MIN_ASSIGNMENT_LEADS} to {MAX_ASSIGNMENT_LEADS} distinct assignment reminder times, from 1 minute to 7 days before the deadline."))
    };
    let values = value
        .as_array()
        .filter(|values| {
            (MIN_ASSIGNMENT_LEADS as usize..=MAX_ASSIGNMENT_LEADS as usize).contains(&values.len())
        })
        .ok_or_else(invalid)?;
    let mut leads = Vec::new();
    for value in values {
        let lead = value
            .as_i64()
            .filter(|lead| (1..=10080).contains(lead))
            .ok_or_else(invalid)?;
        if leads.contains(&lead) {
            return Err(invalid());
        }
        leads.push(lead);
    }
    Ok(leads)
}

/// Writes the resolved value of each preference into `notifications`, so shells
/// and reminders read one.
pub fn resolve(notifications: &mut Value) -> Result<(), RuleError> {
    let resolved = notification_preferences(notifications);
    let assignment_leads = assignment_lead_minutes(notifications)?;
    for (name, value) in [
        ("classes", json!(resolved.classes)),
        ("classLeadMinutes", json!(resolved.class_lead_minutes)),
        ("exams", json!(resolved.exams)),
        ("examLeadMinutes", json!(resolved.exam_lead_minutes)),
        ("quizzes", json!(resolved.quizzes)),
        ("assignments", json!(resolved.assignments)),
        ("assignmentLeadMinutes", json!(assignment_leads)),
    ] {
        notifications[name] = value;
    }
    Ok(())
}
