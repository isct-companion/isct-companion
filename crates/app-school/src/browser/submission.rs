//! One user-requested upload to an assignment's draft file area. Never submits the form.
//! Every shell hands files here: desktop from an assignment workspace, the
//! phones from what was shared into the app. The page names its draft area,
//! Core uploads the files into it over the token (`HandInUploads`), and the
//! page lists them; the person saves the form.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::{Deserialize, Serialize};
use std::{path::PathBuf, time::Duration};
use tokio::{sync::watch, time::Instant};
use url::Url;

use crate::moodle::submission::{
    Exceeded, Limit, LmsModule, SubmissionRules, TransportError, UploadFile,
};
use app_rules::school::lms::is_lms_origin;

/// Reads the draft area of an assignment's page, then shows how the upload
/// went and lists the files; run with one request, or with the id of one to
/// stop.
const ASSIGNMENT_UPLOAD: &str = include_str!("../../assets/assignment-upload.js");
const REQUEST_PARAM: &str = "isctDraftRequest";
/// How long a queued upload waits for its page to load.
const PAGE_WAIT: Duration = Duration::from_secs(300);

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
    /// `notice` says which file exceeds which limit, in the person's language.
    #[error("{notice}")]
    Limit { limit: Limit, notice: String },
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
            Self::Limit { .. } => C::SubmissionLimit,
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

type Outcome = Option<Result<(), SubmissionError>>;

/// The pending upload a phone's hand-in page waits on and can cancel when
/// it closes.
pub struct DraftUpload {
    pub id: String,
    pub url: String,
    outcome: watch::Receiver<Outcome>,
}

impl DraftUpload {
    /// Whether the files reached the page's draft area. Ends with an error
    /// when the page did not open in time or the upload was cancelled.
    pub async fn uploaded(&self) -> Result<(), SubmissionError> {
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
/// language. The limit lines name the file as `{file}` and the assignment's
/// limit as `{max}`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmissionMessages {
    pub waiting: String,
    pub queued: String,
    pub failed: String,
    pub too_many_files: String,
    pub file_too_large: String,
    pub file_type: String,
    pub file_name: String,
    /// A chosen file has the name of one the submission already holds.
    pub file_name_taken: String,
}

impl SubmissionMessages {
    /// The line for files over a limit of the assignment `rules` sets.
    pub(crate) fn exceeded(&self, exceeded: &Exceeded, rules: &SubmissionRules) -> SubmissionError {
        let (template, max) = match exceeded.limit {
            Limit::Files => (&self.too_many_files, rules.max_files.to_string()),
            Limit::FileSize => (&self.file_too_large, size(rules.max_file_bytes)),
            Limit::FileType => (&self.file_type, rules.file_types.join(", ")),
            Limit::FileName => (&self.file_name, String::new()),
        };
        SubmissionError::Limit {
            limit: exceeded.limit,
            notice: template
                .replace("{file}", exceeded.file.as_deref().unwrap_or_default())
                .replace("{max}", &max),
        }
    }
}

impl SubmissionMessages {
    pub(crate) fn name_taken(&self, file: &str) -> SubmissionError {
        SubmissionError::Limit {
            limit: Limit::FileName,
            notice: self.file_name_taken.replace("{file}", file),
        }
    }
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
    scoped: bool,
    expires: Instant,
    outcome: Option<watch::Sender<Outcome>>,
}

impl PendingSubmission {
    pub(super) fn new(
        raw: &str,
        module: LmsModule,
        files: Vec<UploadFile>,
        messages: SubmissionMessages,
    ) -> Result<Self, SubmissionError> {
        let url = submission_url(raw)?.to_string();
        if files.is_empty() {
            return Err(SubmissionError::InvalidInput(
                "Choose at least one file.".into(),
            ));
        }
        Ok(Self {
            request: uuid::Uuid::new_v4().to_string(),
            url,
            module,
            files,
            messages,
            scoped: false,
            expires: Instant::now() + PAGE_WAIT,
            outcome: None,
        })
    }

    /// A distinct URL lets both native hosts correlate a load even when their
    /// WebView callbacks carry no navigation action ID.
    pub(crate) fn scope_to_request(&mut self) -> Result<DraftUpload, SubmissionError> {
        let mut url = submission_url(&self.url)?;
        url.query_pairs_mut()
            .append_pair(REQUEST_PARAM, &self.request);
        self.url = url.to_string();
        self.scoped = true;
        let (sender, outcome) = watch::channel(None);
        self.outcome = Some(sender);
        Ok(DraftUpload {
            id: self.request.clone(),
            url: self.url.clone(),
            outcome,
        })
    }

    /// Tells the waiting page how the upload ended.
    pub(crate) fn report(&self, result: Result<(), SubmissionError>) {
        if let Some(outcome) = &self.outcome {
            outcome.send_replace(Some(result));
        }
    }

    pub(crate) fn expires(&self) -> Instant {
        self.expires
    }

    pub(crate) fn expired(&self) -> bool {
        Instant::now() >= self.expires
    }

    pub(super) fn matches(&self, raw: &str) -> bool {
        let Ok(url) = Url::parse(raw) else {
            return false;
        };
        if url.query_pairs().filter(|(key, _)| key == "id").count() != 1
            || url.query_pairs().filter(|(key, _)| key == "action").count() != 1
            || !url
                .query_pairs()
                .any(|(key, value)| key == "action" && value == "editsubmission")
        {
            return false;
        }
        let Ok(mut canonical) = submission_url(raw) else {
            return false;
        };
        if self.scoped {
            let mut requests = url.query_pairs().filter(|(key, _)| key == REQUEST_PARAM);
            if !requests
                .next()
                .is_some_and(|(_, value)| value == self.request)
                || requests.next().is_some()
            {
                return false;
            }
            canonical
                .query_pairs_mut()
                .append_pair(REQUEST_PARAM, &self.request);
        }
        canonical.as_str() == self.url
    }

    /// Shows the waiting line and answers the page's draft item id, as
    /// `{"draft": id}`, or `null` when the page has no file area to fill.
    pub(super) fn probe_script(&self) -> String {
        script(&serde_json::json!({
            "mode": "probe",
            "request": self.request,
            "url": self.url,
            "scoped": self.scoped,
            "status": self.messages.waiting,
        }))
    }

    /// Shows how the upload ended and fetches the file list again, in
    /// place, so the draft item id stays the same: a failure may come after
    /// some files went up.
    pub(super) fn finish_script(&self, result: &Result<(), SubmissionError>) -> String {
        let status = match result {
            Ok(()) => &self.messages.queued,
            Err(SubmissionError::Limit { notice, .. }) => notice,
            Err(_) => &self.messages.failed,
        };
        script(&serde_json::json!({
            "mode": "finish",
            "request": self.request,
            "url": self.url,
            "scoped": self.scoped,
            "status": status,
        }))
    }
}

fn script(request: &serde_json::Value) -> String {
    format!("{ASSIGNMENT_UPLOAD}({request});")
}

/// The draft item id a probe answered.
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

pub(crate) fn cancel_script(id: &str) -> String {
    script(&serde_json::json!({ "cancelRequest": id }))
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
