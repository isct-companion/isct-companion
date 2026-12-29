//! The LMS writes over the token REST service: the closed list of writes,
//! the draft upload, and the reads every write is checked against and
//! settled by (`approach/lms-token-rest-transport`). The submission service
//! (desktop, `agent`) uploads, saves and removes; the person's own hand-in
//! ([`HandInUploads`], every shell) only uploads into the draft area of the
//! edit page they have open, and they save it there. [`PrivateFile`] keeps one
//! file of the app's own in the person's private files, apart from every
//! assignment.
//!
//! No read path reaches a write. [`MoodleWrite`] never leaves this module.
//! Every save or removal takes the submission service's `WriteGrant`, which
//! only who makes the transport gets; an upload goes only into a draft area,
//! which changes no submission until it is saved. Writes follow the read rules:
//! a POST form with the token in the body, redirects off, TLS verified, the
//! app User-Agent (all from `hosts::Http`), the error envelope and any warning
//! taken as failure, and no token in a URL or a log line. Reads run as
//! operations of the LMS site session under the write's account permit
//! (`WritePermit`), which the service holds from its preflight read through
//! the upload and the save; a write goes out on one attempt and never runs
//! again. A verification also downloads the submitted files over the token
//! (a POST to `webservice/pluginfile.php`, a read) so the service can
//! compare their content with the snapshot.
mod contract;
mod hand_in;
mod limits;
mod private_file;

pub use contract::{
    LmsIdentity, LmsModule, RemoteContent, RemoteFile, RemoteState, RemoteStatus, RemoteSubmission,
    SubmissionRules, TransportError, UploadFile, WritePermit,
};
#[cfg(feature = "agent")]
pub use contract::{SubmissionTransport, WriteGrant};
pub use hand_in::HandInUploads;
pub use limits::{excess, Excess, HandInLimits};
#[cfg(feature = "agent")]
pub use limits::{within_limits, Breach, Limit};
pub use private_file::{PrivateCopy, PrivateFile};

use super::{
    envelope::{form_fields, has_warnings, rest_result},
    lms_url,
    mapping::{submission_setting, takes_files},
    rest::TokenTransport,
    MoodleClient, MoodleError, MoodleFunction,
};
use crate::{
    hosts::{Host, NetError, NetRequest, Response},
    session::{
        auth::SchoolAuthProfile, AccountWait, Attempt, Blocked, Operation, Permit, RunError,
        SchoolSessions, Site,
    },
};
use app_infra::http::{Body, BoxFuture, Limits};
use app_rules::school::lms::{id_of, LMS_WWWROOT};
use reqwest::Method;
use serde_json::{json, Value};
#[cfg(feature = "agent")]
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};

/// The closed list of LMS writes, from the write survey (`docs/lms-api`).
#[derive(Clone, Copy)]
enum MoodleWrite {
    /// `webservice/upload.php`: one file into the person's draft area.
    UploadDraftFile,
    /// `mod_assign_save_submission`: the draft area replaces the file area;
    /// with drafts off, this is the submission.
    #[cfg(feature = "agent")]
    SaveSubmission,
    /// `mod_assign_remove_submission`: deletes the submission's content.
    #[cfg(feature = "agent")]
    RemoveSubmission,
    /// Adds a draft area's files to the person's private files.
    AddPrivateFiles,
    /// A draft copy of the private files, to change and put back.
    PreparePrivateFiles,
    DeleteDraftFiles,
    UpdatePrivateFiles,
}

impl MoodleWrite {
    const fn name(self) -> &'static str {
        match self {
            Self::UploadDraftFile => "webservice/upload.php",
            #[cfg(feature = "agent")]
            Self::SaveSubmission => "mod_assign_save_submission",
            #[cfg(feature = "agent")]
            Self::RemoveSubmission => "mod_assign_remove_submission",
            Self::AddPrivateFiles => "core_user_add_user_private_files",
            Self::PreparePrivateFiles => "core_user_prepare_private_files_for_edition",
            Self::DeleteDraftFiles => "core_files_delete_draft_files",
            Self::UpdatePrivateFiles => "core_user_update_private_files",
        }
    }
}

/// A read's deadline, from its start: a sign-in, a few calls and the
/// submitted files.
const READ_DEADLINE: Duration = Duration::from_secs(5 * 60);
/// A write's attempt outlives its requests, which carry their own limits.
const WRITE_DEADLINE: Duration = Duration::from_secs(60 * 60);

/// The transport `Core` gives the submission service.
#[cfg(feature = "agent")]
pub struct LmsSubmissions {
    client: Arc<MoodleClient>,
    sessions: SchoolSessions,
}

/// A permit for the LMS account as it is now.
fn lms_permit(sessions: &SchoolSessions) -> Result<WritePermit, TransportError> {
    sessions
        .permit(SchoolAuthProfile::Science)
        .map(WritePermit)
        .ok_or_else(|| TransportError::NotSent("signing out or resetting".into()))
}

/// The submission read, as an operation of the LMS site session.
struct ReadSubmission<'a> {
    client: &'a Arc<MoodleClient>,
    module: LmsModule,
    content: bool,
}

impl Operation for ReadSubmission<'_> {
    type Output = RemoteSubmission;
    type Error = MoodleError;

    fn attempt(
        &mut self,
        attempt: Attempt,
    ) -> BoxFuture<'_, Result<RemoteSubmission, MoodleError>> {
        Box::pin(
            async move { read_submission(self.client, &attempt, self.module, self.content).await },
        )
    }
}

/// One assignment's submission over `permit`, as the LMS holds it now.
async fn read(
    client: &Arc<MoodleClient>,
    sessions: &SchoolSessions,
    permit: &Permit,
    module: LmsModule,
    content: bool,
) -> Result<RemoteSubmission, TransportError> {
    sessions
        .run(
            Site::Lms,
            permit,
            tokio::time::Instant::now() + READ_DEADLINE,
            &mut ReadSubmission { client, module, content },
        )
        .await
        .map_err(run_error)
}

/// A write's attempt: nothing sent yet. Its token writes need no site
/// session; only a token launch gets one.
async fn write_attempt(sessions: &SchoolSessions, permit: &Permit) -> Attempt {
    sessions
        .write_attempt(Site::Lms, permit, tokio::time::Instant::now() + WRITE_DEADLINE)
        .await
}

/// The user id a removal names, as an operation.
#[cfg(feature = "agent")]
struct ReadUser<'a>(&'a LmsSubmissions);

#[cfg(feature = "agent")]
impl Operation for ReadUser<'_> {
    type Output = u64;
    type Error = MoodleError;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<u64, MoodleError>> {
        Box::pin(async move {
            let info = TokenTransport::new(self.0.client.clone())
                .call(&attempt, MoodleFunction::SiteInfo, &json!({}))
                .await?;
            id_of(info.get("userid")).ok_or(MoodleError::Malformed("site user"))
        })
    }
}

/// A read that ended without its answer.
fn run_error(error: RunError<MoodleError>) -> TransportError {
    match error {
        RunError::Op(error) => read_error(error),
        RunError::Blocked(Blocked { wait: AccountWait::Person, .. }) => {
            TransportError::SignInRequired
        }
        RunError::Blocked(_) | RunError::Offline => {
            TransportError::NotSent("the school cannot be reached now".into())
        }
        RunError::Net(error) => TransportError::NotSent(error.to_string()),
        RunError::Cancelled => TransportError::NotSent("signed out or reset".into()),
        RunError::Deadline => TransportError::NotSent("timed out".into()),
    }
}

/// The site, the assignment's settings and its current submission.
async fn read_submission(
    client: &Arc<MoodleClient>,
    attempt: &Attempt,
    module: LmsModule,
    content: bool,
) -> Result<RemoteSubmission, MoodleError> {
    let course = module
        .course
        .ok_or(MoodleError::Malformed("assignment course"))?;
    let transport = TokenTransport::new(client.clone());
    let info = transport
        .call(attempt, MoodleFunction::SiteInfo, &json!({}))
        .await?;
    let user_id = id_of(info.get("userid")).ok_or(MoodleError::Malformed("site user"))?;
    let site = info
        .get("siteurl")
        .and_then(Value::as_str)
        .unwrap_or(LMS_WWWROOT)
        .trim_end_matches('/')
        .to_string();
    let listed = transport
        .call_bulk(attempt, MoodleFunction::AssignGetAssignments, &json!({"courseids": [course]}))
        .await?;
    if has_warnings(&listed) {
        return Err(MoodleError::Partial);
    }
    let assignment = listed
        .get("courses")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|course| course.get("assignments").and_then(Value::as_array))
        .flatten()
        .find(|assignment| id_of(assignment.get("cmid")) == Some(module.cmid))
        .ok_or(MoodleError::Malformed("assignment not listed"))?;
    let assign_id = id_of(assignment.get("id")).ok_or(MoodleError::Malformed("assignment id"))?;
    let status = transport
        .call(
            attempt,
            MoodleFunction::AssignGetSubmissionStatus,
            &json!({"assignid": assign_id}),
        )
        .await?;
    // A partial status could hide the submission a write would replace.
    if status
        .get("warnings")
        .and_then(Value::as_array)
        .is_some_and(|warnings| !warnings.is_empty())
    {
        return Err(MoodleError::Partial);
    }
    let state = remote_state(&status)?;
    // Only the submission service compares what it wrote.
    #[cfg(feature = "agent")]
    let content = if content {
        submitted_content(client, attempt, &status, &site).await
    } else {
        None
    };
    #[cfg(not(feature = "agent"))]
    let content = {
        let _ = content;
        None
    };
    Ok(RemoteSubmission {
        identity: LmsIdentity { site, user_id },
        assign_id,
        cmid: module.cmid,
        state,
        rules: rules(assignment, &status, &info),
        content,
    })
}

/// Each submitted file's sha256, downloaded over the token from the
/// address the status names, which must be the LMS's own. `None` when
/// any file cannot be read: the service then cannot tell content apart.
#[cfg(feature = "agent")]
async fn submitted_content(
    client: &MoodleClient,
    attempt: &Attempt,
    status: &Value,
    site: &str,
) -> Option<Vec<RemoteContent>> {
    let token = client.token(attempt).await.ok()?;
    let mut content = Vec::new();
    for (name, bytes, url) in submitted_files(status)? {
        let url = url::Url::parse(&url).ok()?;
        let own = url::Url::parse(site).ok()?;
        if url.scheme() != "https" || url.host_str() != own.host_str() {
            return None;
        }
        let response = attempt
            .bare(NetRequest {
                host: Host::Moodle.name(),
                method: Method::POST,
                url,
                headers: Vec::new(),
                body: Body::Form(vec![("token".into(), token.expose().to_string())]),
                limits: download_limits(bytes),
            })
            .await
            .ok()?;
        if response.status != 200 || response.body.len() as u64 != bytes {
            return None;
        }
        let mut hasher = Sha256::new();
        hasher.update(&response.body);
        content.push(RemoteContent {
            name,
            sha256: data_encoding::HEXLOWER.encode(&hasher.finalize()),
        });
    }
    Some(content)
}

/// Uploads `file` into the draft area `draft`, or a new one for 0, and
/// answers the LMS's record of it, which may be a refusal.
async fn upload_file(
    client: &MoodleClient,
    attempt: &Attempt,
    draft: u64,
    file: &UploadFile,
) -> Result<Value, TransportError> {
    // The path was checked when the file was chosen; a link put there
    // since is not followed.
    let kind = tokio::fs::symlink_metadata(&file.path)
        .await
        .map_err(|error| TransportError::NotSent(error.to_string()))?;
    if !kind.is_file() {
        return Err(TransportError::NotSent("not a file".into()));
    }
    let contents = tokio::fs::read(&file.path)
        .await
        .map_err(|error| TransportError::NotSent(error.to_string()))?;
    if contents.len() as u64 != file.bytes {
        return Err(TransportError::NotSent("the snapshot changed".into()));
    }
    upload_bytes(client, attempt, draft, &file.name, &contents).await
}

async fn upload_bytes(
    client: &MoodleClient,
    attempt: &Attempt,
    draft: u64,
    name: &str,
    contents: &[u8],
) -> Result<Value, TransportError> {
    let token = client.token(attempt).await.map_err(read_error)?;
    let boundary = format!("IsctCompanion{}", uuid::Uuid::new_v4().simple());
    let body = multipart(
        &boundary,
        &[
            ("token", token.expose()),
            ("filearea", "draft"),
            ("filepath", "/"),
            ("itemid", &draft.to_string()),
        ],
        name,
        contents,
    );
    let response = attempt
        .bare(NetRequest {
            host: Host::Moodle.name(),
            method: Method::POST,
            url: lms_url(MoodleWrite::UploadDraftFile.name()).map_err(read_error)?,
            headers: Vec::new(),
            body: Body::Bytes {
                content_type: format!("multipart/form-data; boundary={boundary}"),
                bytes: body.into(),
            },
            limits: upload_limits(contents.len() as u64),
        })
        .await
        .map_err(sent_error)?;
    answer(attempt, &response)?
        .get_mut(0)
        .map(Value::take)
        .ok_or_else(|| TransportError::Uncertain("upload answer".into()))
}

/// One write over REST. Moodle checks the token before running the
/// function, so a refused token means nothing was done.
async fn post_write(
    client: &MoodleClient,
    attempt: &Attempt,
    write: MoodleWrite,
    args: &Value,
) -> Result<Value, TransportError> {
    let token = client.token(attempt).await.map_err(read_error)?;
    let mut form = vec![
        ("wstoken".to_string(), token.expose().to_string()),
        ("wsfunction".to_string(), write.name().to_string()),
        ("moodlewsrestformat".to_string(), "json".to_string()),
    ];
    form.extend(form_fields(args));
    let response = attempt
        .bare(NetRequest {
            host: Host::Moodle.name(),
            method: Method::POST,
            url: lms_url("webservice/rest/server.php").map_err(read_error)?,
            headers: Vec::new(),
            body: Body::Form(form),
            limits: Limits::page(),
        })
        .await
        .map_err(sent_error)?;
    answer(attempt, &response)
}

#[cfg(feature = "agent")]
impl LmsSubmissions {
    /// The transport, and the grant its writes take (`WriteGrant`).
    pub fn new(client: Arc<MoodleClient>, sessions: SchoolSessions) -> (Self, WriteGrant) {
        (Self { client, sessions }, WriteGrant { _sealed: () })
    }

    async fn post(
        &self,
        _grant: &WriteGrant,
        permit: &WritePermit,
        write: MoodleWrite,
        args: &Value,
    ) -> Result<Value, TransportError> {
        let attempt = write_attempt(&self.sessions, &permit.0).await;
        post_write(&self.client, &attempt, write, args).await
    }

    /// The user id a removal names, from a fresh site info read.
    async fn user_id(&self, permit: &WritePermit) -> Result<u64, TransportError> {
        self.sessions
            .run(
                Site::Lms,
                &permit.0,
                tokio::time::Instant::now() + READ_DEADLINE,
                &mut ReadUser(self),
            )
            .await
            .map_err(run_error)
    }
}

#[cfg(feature = "agent")]
impl SubmissionTransport for LmsSubmissions {
    fn permit(&self) -> Result<WritePermit, TransportError> {
        lms_permit(&self.sessions)
    }

    fn read(
        self: Arc<Self>,
        permit: Arc<WritePermit>,
        module: LmsModule,
        content: bool,
    ) -> BoxFuture<'static, Result<RemoteSubmission, TransportError>> {
        Box::pin(
            async move { read(&self.client, &self.sessions, &permit.0, module, content).await },
        )
    }

    fn upload<'a>(
        &'a self,
        grant: &'a WriteGrant,
        permit: &'a WritePermit,
        files: &'a [UploadFile],
    ) -> BoxFuture<'a, Result<u64, TransportError>> {
        let _ = grant;
        Box::pin(async move {
            let attempt = write_attempt(&self.sessions, &permit.0).await;
            // The first file creates the draft area the rest go into.
            let mut draft = 0;
            for file in files {
                let record = upload_file(&self.client, &attempt, draft, file).await?;
                if let Some(kind) = record.get("errortype").and_then(Value::as_str) {
                    return Err(TransportError::Rejected(kind.chars().take(64).collect()));
                }
                if record.get("filename").and_then(Value::as_str) != Some(file.name.as_str()) {
                    return Err(TransportError::Rejected("stored under another name".into()));
                }
                draft = id_of(record.get("itemid"))
                    .filter(|item| draft == 0 || *item == draft)
                    .ok_or_else(|| TransportError::Uncertain("draft area".into()))?;
            }
            if draft == 0 {
                return Err(TransportError::NotSent("no files".into()));
            }
            Ok(draft)
        })
    }

    fn save<'a>(
        &'a self,
        grant: &'a WriteGrant,
        permit: &'a WritePermit,
        assign_id: u64,
        draft: u64,
    ) -> BoxFuture<'a, Result<(), TransportError>> {
        Box::pin(async move {
            let value = self
                .post(
                    grant,
                    permit,
                    MoodleWrite::SaveSubmission,
                    &json!({
                        "assignmentid": assign_id,
                        "plugindata": {"files_filemanager": draft},
                    }),
                )
                .await?;
            // A list of warnings; empty is the only success, and the
            // service still reads the submission back.
            match value
                .as_array()
                .or_else(|| value.get("warnings").and_then(Value::as_array))
            {
                Some(warnings) if warnings.is_empty() => Ok(()),
                Some(warnings) => Err(TransportError::Rejected(warning_codes(warnings))),
                None => Err(TransportError::Uncertain("save answer".into())),
            }
        })
    }

    fn remove<'a>(
        &'a self,
        grant: &'a WriteGrant,
        permit: &'a WritePermit,
        assign_id: u64,
    ) -> BoxFuture<'a, Result<(), TransportError>> {
        Box::pin(async move {
            let user_id = self.user_id(permit).await?;
            let value = self
                .post(
                    grant,
                    permit,
                    MoodleWrite::RemoveSubmission,
                    &json!({"userid": user_id, "assignid": assign_id}),
                )
                .await?;
            let warnings = value
                .get("warnings")
                .and_then(Value::as_array)
                .map(|warnings| warning_codes(warnings.as_slice()))
                .filter(|codes| !codes.is_empty());
            match (value.get("status").and_then(Value::as_bool), warnings) {
                (Some(true), None) => Ok(()),
                (Some(_), Some(codes)) => Err(TransportError::Rejected(codes)),
                (Some(false), None) => Err(TransportError::Rejected("not removed".into())),
                (None, _) => Err(TransportError::Uncertain("remove answer".into())),
            }
        })
    }
}

/// The current attempt's submission. Absent means nothing was ever saved;
/// a status this version does not know is refused rather than guessed.
fn remote_state(status: &Value) -> Result<RemoteState, MoodleError> {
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
fn rules(assignment: &Value, status: &Value, info: &Value) -> SubmissionRules {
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
            number(info.get("usermaxuploadfilesize")).max(0) as u64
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
fn submitted_files(status: &Value) -> Option<Vec<(String, u64, String)>> {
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

/// A submitted file's download: its size, plus Moodle's answer.
#[cfg(feature = "agent")]
fn download_limits(bytes: u64) -> Limits {
    Limits {
        max_bytes: usize::try_from(bytes)
            .unwrap_or(usize::MAX)
            .saturating_add(64 * 1024),
        deadline: Duration::from_secs(60 + bytes / (128 * 1024)),
    }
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

/// The warning codes of a refused write, for logs; never their messages.
#[cfg(feature = "agent")]
fn warning_codes(warnings: &[Value]) -> String {
    warnings
        .iter()
        .filter_map(|warning| warning.get("warningcode").and_then(Value::as_str))
        .map(|code| code.chars().take(64).collect::<String>())
        .collect::<Vec<_>>()
        .join(",")
}

/// A write's HTTP answer: the error envelope first, as for reads. A gateway
/// refusal (4xx) never reached Moodle; a 5xx or an unreadable body may have.
fn answer(attempt: &Attempt, response: &Response) -> Result<Value, TransportError> {
    // The maintenance page answered instead: the write did not run.
    MoodleClient::maintenance(attempt, response).map_err(read_error)?;
    match response.status {
        200 => rest_result(&response.body).map_err(|error| {
            match MoodleClient::envelope_error(attempt, error) {
                MoodleError::Malformed(what) => TransportError::Uncertain(what.into()),
                other => read_error(other),
            }
        }),
        status @ 400..=499 => Err(TransportError::Rejected(format!("HTTP {status}"))),
        status => Err(TransportError::Uncertain(format!("HTTP {status}"))),
    }
}

/// A failed read, or a write refused before it ran.
fn read_error(error: MoodleError) -> TransportError {
    match error {
        MoodleError::SignInRequired | MoodleError::InvalidToken | MoodleError::InvalidSesskey => {
            TransportError::SignInRequired
        }
        MoodleError::Api(code) | MoodleError::ServiceUnavailable(code) => {
            TransportError::Rejected(code)
        }
        other => TransportError::NotSent(other.to_string()),
    }
}

/// A write whose request failed: only a failure before anything left the
/// device proves nothing reached the LMS.
fn sent_error(error: NetError) -> TransportError {
    match error {
        NetError::Offline
        | NetError::Dns
        | NetError::Tls(_)
        | NetError::HostPaused { .. }
        | NetError::Invalid(_) => TransportError::NotSent(error.to_string()),
        other => TransportError::Uncertain(other.to_string()),
    }
}

/// Time for a file to go up on a slow connection, plus Moodle's answer.
fn upload_limits(bytes: u64) -> Limits {
    Limits {
        max_bytes: 1024 * 1024,
        deadline: Duration::from_secs(60 + bytes / (128 * 1024)),
    }
}

/// A `multipart/form-data` body: `fields`, then the file as `file_1`, its
/// name escaped as PHP reads it.
fn multipart(boundary: &str, fields: &[(&str, &str)], name: &str, contents: &[u8]) -> Vec<u8> {
    let name = name
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ");
    let mut body = Vec::with_capacity(contents.len() + 1024);
    for (field, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file_1\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(contents);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}
