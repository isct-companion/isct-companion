//! The read every write is checked against and settled by.
use super::{
    errors::run_error,
    remote::{remote_state, rules},
    LmsIdentity, LmsModule, RemoteSubmission, TransportError, READ_DEADLINE,
};
#[cfg(feature = "agent")]
use super::{remote::submitted_files, RemoteContent};
#[cfg(feature = "agent")]
use crate::hosts::{Host, NetRequest};
use crate::{
    moodle::{
        envelope::has_warnings, rest::TokenTransport, MoodleClient, MoodleError, MoodleFunction,
    },
    session::{Attempt, Operation, Permit, SchoolSessions, Site},
};
use app_infra::http::BoxFuture;
#[cfg(feature = "agent")]
use app_infra::http::{Body, Limits};
use app_rules::school::lms::id_of;
#[cfg(feature = "agent")]
use reqwest::Method;
use serde_json::{json, Value};
#[cfg(feature = "agent")]
use sha2::{Digest, Sha256};
use std::sync::Arc;
#[cfg(feature = "agent")]
use std::time::Duration;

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
pub(super) async fn read(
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
    let info = transport.site_info(attempt).await?;
    let user_id = info.user_id()?;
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
        submitted_content(client, attempt, &status, &info.site).await
    } else {
        None
    };
    #[cfg(not(feature = "agent"))]
    let content = {
        let _ = content;
        None
    };
    Ok(RemoteSubmission {
        rules: rules(assignment, &status, info.max_upload_bytes),
        identity: LmsIdentity { site: info.site, user_id },
        assign_id,
        cmid: module.cmid,
        state,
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
