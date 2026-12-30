//! The writes of the submission service (desktop): upload, save, remove.
use super::{
    errors::{answer, read_error, run_error, sent_error, warning_codes},
    read::read,
    upload::upload_file,
    write_attempt, LmsModule, MoodleWrite, RemoteSubmission, SubmissionTransport, TransportError,
    UploadFile, WriteGrant, WritePermit, READ_DEADLINE,
};
use crate::{
    hosts::{Host, NetRequest},
    moodle::{
        client::lms_url, envelope::form_fields, rest::TokenTransport, MoodleClient, MoodleError,
    },
    session::{auth::SchoolAuthProfile, Attempt, Operation, SchoolSessions, Site},
};
use app_infra::http::{Body, BoxFuture, Limits};
use app_rules::school::lms::id_of;
use reqwest::Method;
use serde_json::{json, Value};
use std::sync::Arc;

/// The transport `Core` gives the submission service.
pub struct LmsSubmissions {
    client: Arc<MoodleClient>,
    sessions: SchoolSessions,
}

/// The user id a removal names, as an operation.
struct ReadUser<'a>(&'a LmsSubmissions);

impl Operation for ReadUser<'_> {
    type Output = u64;
    type Error = MoodleError;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<u64, MoodleError>> {
        Box::pin(async move {
            let transport = TokenTransport::new(self.0.client.clone());
            transport.site_info(&attempt).await?.user_id()
        })
    }
}

impl LmsSubmissions {
    /// The transport, and the grant its writes take (`WriteGrant`).
    pub fn new(client: Arc<MoodleClient>, sessions: SchoolSessions) -> (Self, WriteGrant) {
        (Self { client, sessions }, WriteGrant { _sealed: () })
    }

    /// One write over REST. Moodle checks the token before running the
    /// function, so a refused token means nothing was done.
    async fn post(
        &self,
        _grant: &WriteGrant,
        permit: &WritePermit,
        write: MoodleWrite,
        args: &Value,
    ) -> Result<Value, TransportError> {
        let attempt = write_attempt(&self.sessions, &permit.0).await;
        let token = self.client.token(&attempt).await.map_err(read_error)?;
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
        answer(&attempt, &response)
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

impl SubmissionTransport for LmsSubmissions {
    fn permit(&self) -> Result<WritePermit, TransportError> {
        let permit = self
            .sessions
            .permit(SchoolAuthProfile::Science)
            .ok_or_else(|| TransportError::NotSent("signing out or resetting".into()))?;
        Ok(WritePermit(permit))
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
