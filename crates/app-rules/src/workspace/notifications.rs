//! The reminder switches and times in `settings.notifications`: their defaults,
//! what may be chosen, and the one resolved value of each.
use crate::error::RuleError;
use crate::workspace::contracts::Notifications;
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

pub fn reminder_lead_options(chosen: &Notifications) -> ReminderLeadOptions {
    let mut exams = EXAM_LEAD_PRESETS.to_vec();
    exams.push(chosen.exam_lead_minutes);
    exams.sort_unstable();
    exams.dedup();

    let mut assignments = ASSIGNMENT_LEAD_PRESETS.to_vec();
    assignments.extend(&chosen.assignment_lead_minutes);
    assignments.sort_unstable_by(|a, b| b.cmp(a));
    assignments.dedup();

    ReminderLeadOptions {
        classes: CLASS_LEAD_PRESETS.to_vec(),
        exams,
        assignments: AssignmentLeadOptions {
            presets: assignments,
            min_selected: MIN_ASSIGNMENT_LEADS,
            max_selected: MAX_ASSIGNMENT_LEADS,
        },
    }
}

/// The stored assignment reminder times, or the default ones.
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

/// Writes the value each stored preference stands for into `notifications`, so
/// shells and reminders read one: every reminder is on by default
/// (`workspace::initial`).
pub fn resolve(notifications: &mut Value) -> Result<(), RuleError> {
    let flag = |name: &str| notifications.get(name).and_then(Value::as_bool);
    let minutes = |name: &str| notifications.get(name).and_then(Value::as_i64);
    let class_lead = minutes("classLeadMinutes").unwrap_or(DEFAULT_CLASS_LEAD_MINUTES);
    let exam_lead = minutes("examLeadMinutes").unwrap_or(DEFAULT_EXAM_LEAD_MINUTES);
    let resolved = [
        ("classes", json!(flag("classes").unwrap_or(true))),
        ("classLeadMinutes", json!(class_lead)),
        ("exams", json!(flag("exams").unwrap_or(true))),
        ("examLeadMinutes", json!(exam_lead)),
        ("quizzes", json!(flag("quizzes").unwrap_or(true))),
        ("assignments", json!(flag("assignments").unwrap_or(true))),
        ("assignmentLeadMinutes", json!(assignment_lead_minutes(notifications)?)),
    ];
    for (name, value) in resolved {
        notifications[name] = value;
    }
    Ok(())
}
