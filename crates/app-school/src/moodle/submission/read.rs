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
        envelope::has_warnings,
        fields::{id, list},
        rest::TokenTransport,
        MoodleClient, MoodleError, MoodleFunction,
    },
    session::{Attempt, Operation, Permit, SchoolSessions, Site},
};
use app_infra::http::BoxFuture;
#[cfg(feature = "agent")]
use app_infra::http::{Body, Limits};
#[cfg(feature = "agent")]
use reqwest::Method;
use serde_json::{json, Value};
#[cfg(feature = "agent")]
use sha2::{Digest, Sha256};
use std::sync::Arc;
#[cfg(feature = "agent")]
use std::time::Duration;

/// One assignment's submission over `permit`, as the LMS holds it now, with
/// the content of its files when `content` asks for it.
pub(super) async fn read_submission(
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
        Box::pin(async move { self.read(&attempt).await })
    }
}

impl ReadSubmission<'_> {
    /// The site, the assignment's settings and its current submission.
    async fn read(&self, attempt: &Attempt) -> Result<RemoteSubmission, MoodleError> {
        let course = self
            .module
            .course
            .ok_or(MoodleError::Malformed("assignment course"))?;
        let transport = TokenTransport::new(self.client.clone());
        let info = transport.site_info(attempt).await?;
        let user_id = info.user_id()?;
        let assignment = self.assignment(&transport, attempt, course).await?;
        let assign_id = id(&assignment, "id").ok_or(MoodleError::Malformed("assignment id"))?;

        let status = transport
            .call(
                attempt,
                MoodleFunction::AssignGetSubmissionStatus,
                &json!({"assignid": assign_id}),
            )
            .await?;
        // A partial status could hide the submission a write would replace.
        if !list(&status, "warnings").is_empty() {
            return Err(MoodleError::Partial);
        }
        let state = remote_state(&status)?;
        // Only the submission service compares what it wrote.
        #[cfg(feature = "agent")]
        let content = if self.content {
            submitted_content(self.client, attempt, &status, &info.site).await
        } else {
            None
        };
        #[cfg(not(feature = "agent"))]
        let content = {
            let _ = self.content;
            None
        };

        Ok(RemoteSubmission {
            rules: rules(&assignment, &status, info.max_upload_bytes),
            identity: LmsIdentity { site: info.site, user_id },
            assign_id,
            cmid: self.module.cmid,
            state,
            content,
        })
    }

    /// The assignment's record among those of `course`.
    async fn assignment(
        &self,
        transport: &TokenTransport,
        attempt: &Attempt,
        course: u64,
    ) -> Result<Value, MoodleError> {
        let function = MoodleFunction::AssignGetAssignments;
        let listed = transport
            .call_bulk(attempt, function, &json!({"courseids": [course]}))
            .await?;
        if has_warnings(&listed) {
            return Err(MoodleError::Partial);
        }
        let mut assignments = list(&listed, "courses")
            .iter()
            .flat_map(|course| list(course, "assignments"));
        assignments
            .find(|assignment| id(assignment, "cmid") == Some(self.module.cmid))
            .cloned()
            .ok_or(MoodleError::Malformed("assignment not listed"))
    }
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
    let files = submitted_files(status).ok()?;
    if files.iter().any(|file| file.url.is_none()) {
        return None;
    }

    let mut content = Vec::new();
    for file in files {
        let url = url::Url::parse(&file.url?).ok()?;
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
                limits: download_limits(file.bytes),
            })
            .await
            .ok()?;
        if response.status != 200 || response.body.len() as u64 != file.bytes {
            return None;
        }
        let mut hasher = Sha256::new();
        hasher.update(&response.body);
        content.push(RemoteContent {
            name: file.name,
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
