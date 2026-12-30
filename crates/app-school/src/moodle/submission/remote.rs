//! What the LMS reports of an assignment and its submission, as a write needs
//! it.
use super::{RemoteFile, RemoteState, RemoteStatus, SubmissionRules};
use crate::moodle::{
    coursework::{submission_setting, takes_files},
    MoodleError,
};
use serde_json::Value;

/// The current attempt's submission. Absent means nothing was ever saved;
/// a status this version does not know is refused rather than guessed.
pub(super) fn remote_state(status: &Value) -> Result<RemoteState, MoodleError> {
    let Some(submission) = status.pointer("/lastattempt/submission") else {
        return Ok(RemoteState {
            attempt: 0,
            status: RemoteStatus::New,
            files: Vec::new(),
            time_modified: 0,
        });
    };
    let state = match submission.get("status").and_then(Value::as_str) {
        Some("new") => RemoteStatus::New,
        Some("draft") => RemoteStatus::Draft,
        Some("submitted") => RemoteStatus::Submitted,
        Some("reopened") => RemoteStatus::Reopened,
        _ => return Err(MoodleError::Malformed("submission status")),
    };
    let files = parse_submission_files(submission)?
        .into_iter()
        .map(|(file, _)| file)
        .collect();
    Ok(RemoteState {
        attempt: number(submission.get("attemptnumber")).max(0) as u32,
        status: state,
        files,
        time_modified: number(submission.get("timemodified")),
    })
}

/// The settings a write depends on, from the assignment record, the
/// submission status and the site's upload limit.
pub(super) fn rules(assignment: &Value, status: &Value, site_limit: u64) -> SubmissionRules {
    let config =
        |plugin: &str, name: &str| submission_setting(assignment, plugin, name).unwrap_or("");
    let flag = |key: &str| number(assignment.get(key)) == 1;
    let last = status.get("lastattempt");
    let last_flag = |key: &str| {
        last.and_then(|last| last.get(key))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let accepting = last
        .and_then(|last| last.get("submissionsenabled"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let cutoff = number(assignment.get("cutoffdate"));
    let extension = number(last.and_then(|last| last.get("extensionduedate")));
    let assignment_limit = config("file", "maxsubmissionsizebytes")
        .parse::<u64>()
        .unwrap_or(0);
    SubmissionRules {
        can_edit: last_flag("canedit"),
        locked: last_flag("locked"),
        drafts: flag("submissiondrafts"),
        statement: flag("requiresubmissionstatement"),
        team: flag("teamsubmission"),
        time_limit: number(assignment.get("timelimit")) > 0,
        files_enabled: takes_files(assignment) == Some(true) && accepting,
        online_text: config("onlinetext", "enabled") == "1",
        max_files: config("file", "maxfilesubmissions").parse().unwrap_or(0),
        // 0 on the assignment means the site's limit for this user.
        max_file_bytes: if assignment_limit > 0 {
            assignment_limit
        } else {
            site_limit
        },
        file_types: config("file", "filetypeslist")
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(str::to_string)
            .collect(),
        // An extension later than the cut-off moves it.
        cutoff: (cutoff > 0).then_some(cutoff.max(extension)),
    }
}

/// The submitted files with their sizes and download addresses, by the
/// same names `remote_state` gives them; `None` when one has no address.
#[cfg(feature = "agent")]
pub(super) fn submitted_files(status: &Value) -> Option<Vec<(String, u64, String)>> {
    let Some(submission) = status.pointer("/lastattempt/submission") else {
        return Some(Vec::new());
    };
    parse_submission_files(submission)
        .ok()?
        .into_iter()
        .map(|(file, url)| Some((file.name, file.bytes, url?.to_string())))
        .collect()
}

fn parse_submission_files(
    submission: &Value,
) -> Result<Vec<(RemoteFile, Option<&str>)>, MoodleError> {
    let mut files = Vec::new();
    for plugin in array(submission.get("plugins")) {
        if plugin.get("type").and_then(Value::as_str) != Some("file") {
            continue;
        }
        for area in array(plugin.get("fileareas")) {
            if area.get("area").and_then(Value::as_str) != Some("submission_files") {
                continue;
            }
            for file in array(area.get("files")) {
                let name = file
                    .get("filename")
                    .and_then(Value::as_str)
                    .ok_or(MoodleError::Malformed("submission file"))?;
                let folder = file
                    .get("filepath")
                    .and_then(Value::as_str)
                    .unwrap_or("/")
                    .trim_start_matches('/');
                files.push((
                    RemoteFile {
                        name: format!("{folder}{name}"),
                        bytes: number(file.get("filesize")).max(0) as u64,
                    },
                    file.get("fileurl").and_then(Value::as_str),
                ));
            }
        }
    }
    Ok(files)
}

fn array(value: Option<&Value>) -> impl Iterator<Item = &Value> {
    value.and_then(Value::as_array).into_iter().flatten()
}

/// A Moodle integer, which some fields send as a string; 0 when absent.
fn number(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
        Some(Value::String(text)) => text.trim().parse().unwrap_or(0),
        _ => 0,
    }
}
