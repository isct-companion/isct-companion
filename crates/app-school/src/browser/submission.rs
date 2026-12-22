//! One user-requested upload to an assignment's draft file area. Never submits the form.
//! Every shell hands files here: desktop from an assignment workspace, the
//! phones from what was shared into the app. The page names its draft area,
//! Core uploads the files into it over the token (`HandInUploads`), and the
//! page lists them; the person saves the form.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::sync::watch;
use url::Url;

use crate::moodle::submission::{
    excess, Excess, LmsModule, RemoteSubmission, TransportError, UploadFile,
};
use app_rules::school::lms::is_lms_origin;

/// Reads the draft area of an assignment's page, then shows how the upload
/// went and lists the files.
const ASSIGNMENT_UPLOAD: &str = include_str!("../../assets/assignment-upload.js");
const REQUEST_PARAM: &str = "isctDraftRequest";

#[derive(Clone, Debug, thiserror::Error, Serialize)]
#[serde(tag = "kind", content = "message", rename_all = "camelCase")]
pub enum SubmissionError {
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Storage(String),
    #[error("{0}")]
    Browser(String),
    #[error("This assignment is no longer available for draft upload.")]
    AssignmentUnavailable,
    #[error("Only files can be handed in.")]
    FilesOnly,
    #[error(transparent)]
    Upload(TransportError),
    #[cfg(feature = "desktop-workspaces")]
    #[error("The workspace folder no longer exists")]
    WorkspaceMissing,
}

impl app_rules::error::Coded for SubmissionError {
    fn code(&self) -> app_rules::error::ErrorCode {
        use app_rules::error::ErrorCode as C;
        match self {
            Self::InvalidInput(_) => C::InvalidInput,
            Self::Storage(_) => C::Storage,
            Self::Browser(_) => C::Platform,
            Self::AssignmentUnavailable => C::HandInUnavailable,
            Self::FilesOnly => C::HandInFilesOnly,
            Self::Upload(error) => error.code(),
            #[cfg(feature = "desktop-workspaces")]
            Self::WorkspaceMissing => C::WorkspaceFolderMissing,
        }
    }
}

/// The chosen files as they are now, by size; none is opened until it goes
/// up, and a file whose size changed by then is not sent.
pub fn selected_files(paths: Vec<(PathBuf, String)>) -> Result<Vec<UploadFile>, SubmissionError> {
    if paths.is_empty() {
        return Err(SubmissionError::InvalidInput(
            "Choose at least one file.".into(),
        ));
    }
    paths
        .into_iter()
        .map(|(path, name)| {
            let metadata = path
                .symlink_metadata()
                .map_err(|error| SubmissionError::Storage(error.to_string()))?;
            if !metadata.is_file() {
                return Err(SubmissionError::FilesOnly);
            }
            Ok(UploadFile {
                name,
                bytes: metadata.len(),
                path,
            })
        })
        .collect()
}

type Outcome = Option<Result<bool, SubmissionError>>;

/// An upload waiting for its page to open at `url`. A phone's hand-in page
/// waits on it and cancels it when it closes.
pub struct DraftUpload {
    pub id: String,
    pub url: String,
    outcome: watch::Receiver<Outcome>,
}

impl DraftUpload {
    /// Once the LMS answered for every file: whether it took them all with
    /// nothing to warn of. The page itself says what it refused or may drop.
    /// Ends with an error when the upload was stopped.
    pub async fn uploaded(&self) -> Result<bool, SubmissionError> {
        let mut outcome = self.outcome.clone();
        let ended = outcome.wait_for(Option::is_some).await;
        match ended.as_deref() {
            Ok(Some(result)) => result.clone(),
            _ => Err(SubmissionError::Browser(
                "The upload stopped before the files went up.".into(),
            )),
        }
    }
}

/// The page's status line while and after the files go up, in the person's
/// language. `refused` gives the LMS's own words as `{reason}`; the last two
/// warn about files that went up, naming the file as `{file}` and the
/// assignment's limit as `{max}`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmissionMessages {
    pub waiting: String,
    pub queued: String,
    pub failed: String,
    pub refused: String,
    pub too_many_files: String,
    pub file_too_large: String,
}

/// A size as Moodle's own pickers show it, in binary units.
fn size(bytes: u64) -> String {
    const KB: u64 = 1024;
    let (value, unit) = match bytes {
        b if b >= KB * KB * KB => (b as f64 / (KB * KB * KB) as f64, "GB"),
        b if b >= KB * KB => (b as f64 / (KB * KB) as f64, "MB"),
        b if b >= KB => (b as f64 / KB as f64, "KB"),
        b => (b as f64, "bytes"),
    };
    if value.fract() == 0.0 {
        format!("{value:.0} {unit}")
    } else {
        format!("{value:.1} {unit}")
    }
}

pub(crate) struct PendingSubmission {
    pub request: String,
    pub url: String,
    pub module: LmsModule,
    pub files: Vec<UploadFile>,
    pub messages: SubmissionMessages,
    /// Its page was opened, and then left before it took the upload.
    pub opened: bool,
    pub left: bool,
    outcome: watch::Sender<Outcome>,
}

impl PendingSubmission {
    pub(super) fn new(
        raw: &str,
        module: LmsModule,
        files: Vec<UploadFile>,
        messages: SubmissionMessages,
    ) -> Result<(Self, DraftUpload), SubmissionError> {
        let request = uuid::Uuid::new_v4().to_string();
        let url = upload_url(raw, &request)?.to_string();
        if files.is_empty() {
            return Err(SubmissionError::InvalidInput(
                "Choose at least one file.".into(),
            ));
        }
        let (sender, outcome) = watch::channel(None);
        let upload = DraftUpload {
            id: request.clone(),
            url: url.clone(),
            outcome,
        };
        let pending = Self {
            request,
            url,
            module,
            files,
            messages,
            opened: false,
            left: false,
            outcome: sender,
        };
        Ok((pending, upload))
    }

    pub(crate) fn report(&self, result: Result<bool, SubmissionError>) {
        self.outcome.send_replace(Some(result));
    }

    pub(super) fn matches(&self, raw: &str) -> bool {
        let Ok(url) = Url::parse(raw) else {
            return false;
        };
        let only = |name: &str, expected: &str| {
            let mut values = url.query_pairs().filter(|(key, _)| key == name);
            values.next().is_some_and(|(_, value)| value == expected) && values.next().is_none()
        };
        only("action", "editsubmission")
            && only(REQUEST_PARAM, &self.request)
            && upload_url(raw, &self.request).is_ok_and(|url| url.as_str() == self.url)
    }

    /// Shows the waiting line and answers the page's draft item id, as
    /// `{"draft": id}`, or `null` when the page has no file area to fill.
    pub(super) fn probe_script(&self) -> String {
        script(&serde_json::json!({
            "mode": "probe",
            "request": self.request,
            "status": self.messages.waiting,
        }))
    }

    /// Says on the page that the upload stopped.
    pub(super) fn stop_script(&self) -> String {
        script(&serde_json::json!({
            "mode": "stop",
            "request": self.request,
            "status": self.messages.failed,
        }))
    }

    /// The warning when the files the LMS took, those without an entry in
    /// `refused`, are over a limit of the assignment `remote`,
    /// whose submitted files the page's draft area still holds unless the
    /// person deleted some there.
    pub(super) fn over_limit(
        &self,
        refused: &[Option<String>],
        remote: &RemoteSubmission,
    ) -> Option<String> {
        let files: Vec<_> = self
            .files
            .iter()
            .zip(refused)
            .filter(|(_, refusal)| refusal.is_none())
            .map(|(file, _)| (file.name.as_str(), file.bytes))
            .collect();
        if files.is_empty() {
            return None;
        }
        let count = remote.state.files.len() + files.len();
        excess(count, &files, &remote.rules).map(|excess| match excess {
            Excess::Files => self
                .messages
                .too_many_files
                .replace("{max}", &remote.rules.max_files.to_string()),
            Excess::FileSize(name) => self
                .messages
                .file_too_large
                .replace("{max}", &size(remote.rules.max_file_bytes))
                .replace("{file}", name),
        })
    }

    pub(super) fn refused(&self, reason: &str) -> String {
        self.messages.refused.replace("{reason}", reason)
    }

    /// The page lists its files again whatever `result`, which holds what to
    /// say of them if anything: a failure may come after some files went up.
    pub(super) fn finish_script(&self, result: &Result<Option<String>, SubmissionError>) -> String {
        let status = match result {
            // The page may never have run the probe.
            Err(SubmissionError::AssignmentUnavailable | SubmissionError::Browser(_)) => {
                return self.stop_script()
            }
            Ok(said) => said.as_ref().unwrap_or(&self.messages.queued).clone(),
            Err(SubmissionError::Upload(TransportError::Rejected(reason))) => self.refused(reason),
            Err(_) => self.messages.failed.clone(),
        };
        script(&serde_json::json!({
            "mode": "finish",
            "request": self.request,
            "status": status,
        }))
    }
}

/// The draft page of `raw` for one upload. A page left open from an earlier
/// upload never has this address, so it cannot take the files.
fn upload_url(raw: &str, request: &str) -> Result<Url, SubmissionError> {
    let mut url = submission_url(raw)?;
    url.query_pairs_mut().append_pair(REQUEST_PARAM, request);
    Ok(url)
}

fn script(request: &serde_json::Value) -> String {
    format!("{ASSIGNMENT_UPLOAD}({request});")
}

pub(super) fn probed_draft(raw: Option<&str>) -> Option<u64> {
    #[derive(Deserialize)]
    struct Probe {
        draft: u64,
    }
    raw.filter(|value| value.len() <= 256)
        .and_then(|value| serde_json::from_str::<Option<Probe>>(value).ok())
        .flatten()
        .map(|probe| probe.draft)
        .filter(|draft| *draft > 0)
}

/// The LMS activity (cmid) `url` hands work in to: an assignment's edit page
/// or its question before a submission or a removal, a quiz being answered.
pub(super) fn handing_in(url: &Url) -> Option<u64> {
    if !is_lms_origin(url) {
        return None;
    }
    let query = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    let path = url.path();
    let id = if path.ends_with("/mod/assign/view.php") {
        query("action")
            .filter(|action| {
                ["editsubmission", "submit", "removesubmissionconfirm"].contains(&action.as_str())
            })
            .and_then(|_| query("id"))
    } else if ["/mod/quiz/attempt.php", "/mod/quiz/summary.php"]
        .iter()
        .any(|page| path.ends_with(page))
    {
        query("cmid")
    } else {
        None
    };
    id?.parse().ok()
}

/// The draft page of the LMS assignment `raw` names, in the one form Core
/// compares and opens.
pub fn submission_url(raw: &str) -> Result<Url, SubmissionError> {
    let invalid = || {
        SubmissionError::InvalidInput(
            "This assignment has no supported LMS submission page.".into(),
        )
    };
    let mut url = Url::parse(raw).map_err(|_| invalid())?;
    if !is_lms_origin(&url) || !url.path().ends_with("/mod/assign/view.php") {
        return Err(invalid());
    }
    if url.query_pairs().filter(|(key, _)| key == "id").count() != 1 {
        return Err(invalid());
    }
    let id = url
        .query_pairs()
        .find(|(key, _)| key == "id")
        .and_then(|(_, value)| value.parse::<u64>().ok())
        .filter(|id| *id > 0)
        .ok_or_else(invalid)?;
    url.set_query(None);
    url.set_fragment(None);
    url.query_pairs_mut()
        .append_pair("id", &id.to_string())
        .append_pair("action", "editsubmission");
    Ok(url)
}
