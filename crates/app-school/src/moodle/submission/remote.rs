//! What the LMS reports of an assignment and its submission, as a write needs
//! it.

use super::{RemoteFile, RemoteState, RemoteStatus, SubmissionRules};
use crate::moodle::{
    coursework::{submission_setting, takes_files},
    fields::{integer, list, text},
    MoodleError,
};
use serde_json::Value;

/// One file of the submission as the status lists it.
pub(super) struct SubmittedFile {
    /// Its name with its folder in the submission.
    pub(super) name: String,
    pub(super) bytes: u64,
    /// Where the submission service downloads it from.
    #[cfg(feature = "agent")]
    pub(super) url: Option<String>,
}

/// The current attempt's submission. Absent means nothing was ever saved;
/// a status this version does not know is refused rather than guessed.
pub(super) fn remote_state(status: &Value) -> Result<RemoteState, MoodleError> {
    let Some(submission) = submission_of(status) else {
        return Ok(RemoteState {
            attempt: 0,
            status: RemoteStatus::New,
            files: Vec::new(),
            time_modified: 0,
        });
    };
    let state = match text(submission, "status") {
        Some("new") => RemoteStatus::New,
        Some("draft") => RemoteStatus::Draft,
        Some("submitted") => RemoteStatus::Submitted,
        Some("reopened") => RemoteStatus::Reopened,
        _ => return Err(MoodleError::Malformed("submission status")),
    };
    let files = submitted_files(status)?.into_iter().map(|file| RemoteFile {
        name: file.name,
        bytes: file.bytes,
    });

    Ok(RemoteState {
        attempt: integer(submission, "attemptnumber").max(0) as u32,
        status: state,
        files: files.collect(),
        time_modified: integer(submission, "timemodified"),
    })
}

/// The files of the current attempt's submission.
pub(super) fn submitted_files(status: &Value) -> Result<Vec<SubmittedFile>, MoodleError> {
    let plugins = submission_of(status).map_or(&[][..], |submission| list(submission, "plugins"));
    plugins
        .iter()
        .filter(|plugin| text(plugin, "type") == Some("file"))
        .flat_map(|plugin| list(plugin, "fileareas"))
        .filter(|area| text(area, "area") == Some("submission_files"))
        .flat_map(|area| list(area, "files"))
        .map(SubmittedFile::parse)
        .collect()
}

fn submission_of(status: &Value) -> Option<&Value> {
    status.pointer("/lastattempt/submission")
}

impl SubmittedFile {
    fn parse(file: &Value) -> Result<Self, MoodleError> {
        let name = text(file, "filename").ok_or(MoodleError::Malformed("submission file"))?;
        let folder = text(file, "filepath")
            .unwrap_or("/")
            .trim_start_matches('/');
        Ok(Self {
            name: format!("{folder}{name}"),
            bytes: integer(file, "filesize").max(0) as u64,
            #[cfg(feature = "agent")]
            url: text(file, "fileurl").map(str::to_owned),
        })
    }
}

/// The settings a write depends on, from the assignment record, the
/// submission status and the site's upload limit.
pub(super) fn rules(assignment: &Value, status: &Value, site_limit: u64) -> SubmissionRules {
    let setting =
        |plugin: &str, name: &str| submission_setting(assignment, plugin, name).unwrap_or_default();
    let is_set = |key: &str| integer(assignment, key) == 1;
    let last = status.get("lastattempt").unwrap_or(&Value::Null);
    let says = |key: &str| last.get(key).and_then(Value::as_bool);

    let accepting = says("submissionsenabled").unwrap_or(true);
    let assignment_limit = setting("file", "maxsubmissionsizebytes")
        .parse::<u64>()
        .unwrap_or(0);
    let cutoff = integer(assignment, "cutoffdate");
    let extension = integer(last, "extensionduedate");
    let file_types = setting("file", "filetypeslist")
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned);

    SubmissionRules {
        can_edit: says("canedit").unwrap_or(false),
        locked: says("locked").unwrap_or(false),
        drafts: is_set("submissiondrafts"),
        statement: is_set("requiresubmissionstatement"),
        team: is_set("teamsubmission"),
        time_limit: integer(assignment, "timelimit") > 0,
        files_enabled: takes_files(assignment) == Some(true) && accepting,
        online_text: setting("onlinetext", "enabled") == "1",
        max_files: setting("file", "maxfilesubmissions").parse().unwrap_or(0),
        // 0 on the assignment means the site's limit for this user.
        max_file_bytes: if assignment_limit > 0 {
            assignment_limit
        } else {
            site_limit
        },
        file_types: file_types.collect(),
        // An extension later than the cut-off moves it.
        cutoff: (cutoff > 0).then_some(cutoff.max(extension)),
    }
}
