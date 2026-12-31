//! `lms.assign`: one's own state of the assignments and quizzes of a course.
use super::fields::{flag, id, list, text};
use crate::pages::lms::work_state;
use app_rules::school::lms::{AssignState, LmsAssignStates, Submission};
use serde_json::Value;

/// One assignment or quiz whose own state is still to be read.
pub(super) struct Work {
    pub(super) cmid: u64,
    /// Moodle's id of the assignment or quiz itself, which its state is asked
    /// with.
    pub(super) id: u64,
    pub(super) settings: WorkSettings,
}

pub(super) enum WorkSettings {
    Assignment {
        takes_files: Option<bool>,
    },
    Quiz {
        /// The best grade there is.
        max: Option<f64>,
        /// The digits its grades are shown with.
        decimals: usize,
    },
}

impl Work {
    pub(super) fn of_assignment(assignment: &Value) -> Option<Self> {
        Some(Self {
            cmid: id(assignment, "cmid")?,
            id: id(assignment, "id")?,
            settings: WorkSettings::Assignment {
                takes_files: takes_files(assignment),
            },
        })
    }

    pub(super) fn of_quiz(quiz: &Value) -> Option<Self> {
        let decimals = quiz.get("decimalpoints").and_then(Value::as_u64);
        Some(Self {
            cmid: id(quiz, "coursemodule")?,
            id: id(quiz, "id")?,
            settings: WorkSettings::Quiz {
                max: decimal(quiz, "grade"),
                decimals: decimals.unwrap_or(2).min(5) as usize,
            },
        })
    }
}

/// One submission plugin's setting on an assignment record.
pub(super) fn submission_setting<'a>(
    assignment: &'a Value,
    plugin: &str,
    name: &str,
) -> Option<&'a str> {
    let setting = submission_settings(assignment).find(|config| {
        text(config, "plugin") == Some(plugin) && text(config, "name") == Some(name)
    })?;
    text(setting, "value")
}

fn submission_settings(assignment: &Value) -> impl Iterator<Item = &Value> {
    list(assignment, "configs")
        .iter()
        .filter(|config| text(config, "subtype") == Some("assignsubmission"))
}

/// Whether an assignment is handed in as files, rather than as online text or
/// outside the LMS; `None` when its record lists no way to hand in.
pub(super) fn takes_files(assignment: &Value) -> Option<bool> {
    if flag(assignment, "nosubmissions", false) {
        return Some(false);
    }
    submission_settings(assignment).next()?;
    Some(submission_setting(assignment, "file", "enabled") == Some("1"))
}

/// `mod_assign_get_submission_status` as the assignment page showed it.
/// The page's graded cell is Moodle's `graded`/`released` grading status;
/// only the exact `submitted` status counts as submitted (a draft does not).
pub(super) fn assignment_state(status: &Value, takes_files: Option<bool>) -> Option<AssignState> {
    let attempt = status.get("lastattempt")?;
    let handed_in = attempt
        .get("submission")
        .or_else(|| attempt.get("teamsubmission"));
    let submission = if matches!(text(attempt, "gradingstatus"), Some("graded" | "released")) {
        Submission::Graded
    } else if handed_in.and_then(|submission| text(submission, "status")) == Some("submitted") {
        Submission::Submitted
    } else {
        Submission::Open
    };
    let grade = status
        .get("feedback")
        .and_then(|feedback| text(feedback, "gradefordisplay"))
        .map(text_of_html)
        .filter(|grade| !grade.is_empty() && grade != "-");

    Some(AssignState {
        accepts_submission: Some(flag(attempt, "canedit", false)),
        takes_files,
        ..work_state(submission, grade)
    })
}

/// A quiz as its view page showed it: graded once a grade is shown,
/// submitted once an attempt is finished, open otherwise. `best` is the answer
/// for the best grade, out of `max`.
pub(super) fn quiz_state(
    attempts: &Value,
    best: &Value,
    max: Option<f64>,
    decimals: usize,
) -> AssignState {
    let finished = list(attempts, "attempts")
        .iter()
        .any(|attempt| text(attempt, "state") == Some("finished"));
    if !finished {
        return work_state(Submission::Open, None);
    }

    let grade = Some(best)
        .filter(|best| flag(best, "hasgrade", false))
        .and_then(|best| decimal(best, "grade"))
        .zip(max)
        .map(|(got, max)| format!("{got:.decimals$} / {max:.decimals$}"));
    let submission = if grade.is_some() {
        Submission::Graded
    } else {
        Submission::Submitted
    };
    work_state(submission, grade)
}

/// A number, which some fields send as a string.
fn decimal(record: &Value, key: &str) -> Option<f64> {
    match record.get(key)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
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

/// The states read, by cmid; an activity without one says nothing of one's
/// work.
pub(super) fn assign_states(
    course_id: u64,
    states: Vec<(u64, Option<AssignState>)>,
) -> LmsAssignStates {
    let states = states
        .into_iter()
        .filter_map(|(cmid, state)| Some((cmid, state?)))
        .collect();
    LmsAssignStates { course_id, states }
}
