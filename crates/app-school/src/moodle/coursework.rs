//! `lms.assign`: one's own state of the assignments and quizzes of a course.
use super::fields::flag;
use crate::pages::SchoolParseError;
use app_rules::school::lms::{id_of, AssignState, LmsAssignStates};
use serde_json::{json, Value};
use std::collections::HashMap;

const MAX_STATES: usize = 500;

/// One submission plugin's setting on an assignment record.
pub(crate) fn submission_setting<'a>(
    assignment: &'a Value,
    plugin: &str,
    name: &str,
) -> Option<&'a str> {
    submission_settings(assignment)
        .find(|config| {
            config.get("plugin").and_then(Value::as_str) == Some(plugin)
                && config.get("name").and_then(Value::as_str) == Some(name)
        })?
        .get("value")?
        .as_str()
}

fn submission_settings(assignment: &Value) -> impl Iterator<Item = &Value> {
    assignment
        .get("configs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|config| config.get("subtype").and_then(Value::as_str) == Some("assignsubmission"))
}

/// Whether an assignment is handed in as files, rather than as online text or
/// outside the LMS; `None` when its record lists no way to hand in.
pub(crate) fn takes_files(assignment: &Value) -> Option<bool> {
    if flag(assignment.get("nosubmissions"), false) {
        return Some(false);
    }
    submission_settings(assignment).next()?;
    Some(submission_setting(assignment, "file", "enabled") == Some("1"))
}

/// `mod_assign_get_submission_status` as the assignment page showed it.
/// The page's graded cell is Moodle's `graded`/`released` grading status;
/// only the exact `submitted` status counts as submitted (a draft does not).
pub(crate) fn assign_state(cmid: u64, status: &Value) -> Option<Value> {
    let attempt = status.get("lastattempt")?;
    let submission = attempt
        .get("submission")
        .or_else(|| attempt.get("teamsubmission"))
        .and_then(|submission| submission.get("status"))
        .and_then(Value::as_str);
    let grading = attempt.get("gradingstatus").and_then(Value::as_str);
    let state = if matches!(grading, Some("graded" | "released")) {
        "graded"
    } else if submission == Some("submitted") {
        "submitted"
    } else {
        "open"
    };
    let grade = status
        .get("feedback")
        .and_then(|feedback| feedback.get("gradefordisplay"))
        .and_then(Value::as_str)
        .map(text_of_html)
        .filter(|grade| !grade.is_empty() && grade != "-");
    Some(json!({
        "cmid": cmid,
        "submission": state,
        "grade": grade,
        "acceptsSubmission": flag(attempt.get("canedit"), false),
    }))
}

/// A quiz as its view page showed it: graded once a grade is shown,
/// submitted once an attempt is finished, open otherwise.
pub(crate) fn quiz_state(cmid: u64, attempts: &Value, best: &Value, quiz: Option<&Value>) -> Value {
    let finished = attempts
        .get("attempts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|attempt| attempt.get("state").and_then(Value::as_str) == Some("finished"));
    let number = |value: Option<&Value>| match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    };
    let decimals = quiz
        .and_then(|quiz| quiz.get("decimalpoints"))
        .and_then(Value::as_u64)
        .unwrap_or(2)
        .min(5) as usize;
    let grade = (finished && flag(best.get("hasgrade"), false))
        .then(|| {
            let got = number(best.get("grade"))?;
            let max = number(quiz?.get("grade"))?;
            Some(format!("{} / {}", format_grade(got, decimals), format_grade(max, decimals)))
        })
        .flatten();
    let submission = if grade.is_some() {
        "graded"
    } else if finished {
        "submitted"
    } else {
        "open"
    };
    json!({"cmid": cmid, "submission": submission, "grade": grade})
}

fn text_of_html(html: &str) -> String {
    scraper::Html::parse_fragment(html)
        .root_element()
        .text()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_grade(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}")
}

/// The trust boundary of `lms.assign`: one state per assignment or quiz, as
/// the transport mapped it.
pub(crate) fn validate_assign(
    course_id: u64,
    rows: Vec<Value>,
) -> Result<LmsAssignStates, SchoolParseError> {
    if rows.len() > MAX_STATES {
        return Err("LMS assignment states exceed the limit".into());
    }
    let mut states = HashMap::with_capacity(rows.len());
    for row in &rows {
        let cmid = id_of(row.get("cmid")).ok_or("LMS assignment state has no activity")?;
        let submission = row
            .get("submission")
            .and_then(Value::as_str)
            .filter(|state| matches!(*state, "open" | "submitted" | "graded"))
            .ok_or("LMS assignment state is unknown")?;
        let grade = row
            .get("grade")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|grade| !grade.is_empty() && grade.chars().count() <= 80)
            .map(str::to_string);
        states.insert(
            cmid,
            AssignState {
                submission: submission.to_string(),
                grade,
                accepts_submission: row.get("acceptsSubmission").and_then(Value::as_bool),
                takes_files: row.get("takesFiles").and_then(Value::as_bool),
            },
        );
    }
    Ok(LmsAssignStates { course_id, states })
}
