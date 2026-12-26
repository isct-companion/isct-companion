//! One file of the app's own in the person's private files at the LMS, where
//! Moodle lets no one but its owner read. Only that name is written or
//! deleted. Moodle deletes a private file by putting back a draft copy of the
//! area without it, so a file the person adds in that moment is lost.
use super::{
    array, lms_permit, post_write, run_error, upload_bytes, write_attempt, MoodleWrite,
    TransportError,
};
use crate::{
    hosts::{Host, NetRequest},
    moodle::{rest::TokenTransport, MoodleClient, MoodleError, MoodleFunction},
    session::{Attempt, Operation, SchoolSessions, Site},
};
use app_infra::http::{Body, BoxFuture, Limits};
use app_rules::school::lms::{id_of, LMS_WWWROOT};
use reqwest::Method;
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

/// Someone waits for the answer, so a school that cannot be reached is not
/// waited out.
const DEADLINE: Duration = Duration::from_secs(30);

pub struct PrivateFile {
    client: Arc<MoodleClient>,
    sessions: SchoolSessions,
    name: &'static str,
}

/// The file as the LMS holds it now.
pub struct PrivateCopy {
    /// The Moodle user whose area this is.
    pub user: u64,
    pub contents: Option<Vec<u8>>,
}

struct Read<'a>(&'a PrivateFile);

impl Operation for Read<'_> {
    type Output = PrivateCopy;
    type Error = MoodleError;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<PrivateCopy, MoodleError>> {
        Box::pin(async move { self.0.read_over(&attempt).await })
    }
}

impl PrivateFile {
    pub fn new(client: Arc<MoodleClient>, sessions: SchoolSessions, name: &'static str) -> Self {
        Self { client, sessions, name }
    }

    pub async fn read(&self) -> Result<PrivateCopy, TransportError> {
        let permit = lms_permit(&self.sessions)?;
        let deadline = tokio::time::Instant::now() + DEADLINE;
        self.sessions
            .run(Site::Lms, &permit.0, deadline, &mut Read(self))
            .await
            .map_err(run_error)
    }

    async fn read_over(&self, attempt: &Attempt) -> Result<PrivateCopy, MoodleError> {
        let transport = TokenTransport::new(self.client.clone());
        let info = transport
            .call(attempt, MoodleFunction::SiteInfo, &json!({}))
            .await?;
        let user = id_of(info.get("userid")).ok_or(MoodleError::Malformed("site user"))?;
        let listed = transport
            .call(
                attempt,
                MoodleFunction::GetFiles,
                &json!({
                    "contextid": -1, "contextlevel": "user", "instanceid": user,
                    "component": "user", "filearea": "private", "itemid": 0,
                    "filepath": "/", "filename": "",
                }),
            )
            .await?;
        let files = listed
            .get("files")
            .filter(|files| files.is_array())
            .ok_or(MoodleError::Malformed("private files"))?;
        let file = array(Some(files)).find(|file| {
            file.get("isdir").and_then(Value::as_bool) == Some(false)
                && file.get("filename").and_then(Value::as_str) == Some(self.name)
        });
        let contents = match file {
            Some(file) => Some(self.download(attempt, file).await?),
            None => None,
        };
        Ok(PrivateCopy { user, contents })
    }

    async fn download(&self, attempt: &Attempt, file: &Value) -> Result<Vec<u8>, MoodleError> {
        // The listing names the web page's address; the token has its own.
        let url = file
            .get("url")
            .and_then(Value::as_str)
            .and_then(|url| url.strip_prefix(LMS_WWWROOT))
            .and_then(|path| path.split('?').next())
            .and_then(|path| path.strip_prefix("/pluginfile.php/"))
            .ok_or(MoodleError::Malformed("private file address"))?;
        let token = self.client.token(attempt).await?;
        let response = attempt
            .bare(NetRequest {
                host: Host::Moodle.name(),
                method: Method::POST,
                url: super::lms_url(&format!("webservice/pluginfile.php/{url}"))?,
                headers: Vec::new(),
                body: Body::Form(vec![("token".into(), token.expose().to_string())]),
                limits: Limits::page(),
            })
            .await?;
        MoodleClient::maintenance(attempt, &response)?;
        // Moodle answers a refusal as JSON of its own, also with 200.
        let size = file.get("filesize").and_then(Value::as_u64);
        if response.status != 200 || Some(response.body.len() as u64) != size {
            return Err(MoodleError::Malformed("private file"));
        }
        Ok(response.body.to_vec())
    }

    /// Writes the file, in place of an earlier one of its name.
    pub async fn write(&self, contents: &[u8]) -> Result<(), TransportError> {
        let permit = lms_permit(&self.sessions)?;
        let attempt = write_attempt(&self.sessions, &permit.0).await;
        let record = upload_bytes(&self.client, &attempt, 0, self.name, contents).await?;
        if let Some(kind) = record.get("errortype").and_then(Value::as_str) {
            return Err(TransportError::Rejected(kind.chars().take(64).collect()));
        }
        let draft = id_of(record.get("itemid"))
            .ok_or_else(|| TransportError::Uncertain("draft area".into()))?;
        let args = json!({ "draftid": draft });
        post_write(&self.client, &attempt, MoodleWrite::AddPrivateFiles, &args).await?;
        Ok(())
    }

    /// Deletes the file, which is there.
    pub async fn delete(&self) -> Result<(), TransportError> {
        let permit = lms_permit(&self.sessions)?;
        let attempt = write_attempt(&self.sessions, &permit.0).await;
        let write = |write, args| {
            let (client, attempt) = (&self.client, &attempt);
            async move { post_write(client, attempt, write, &args).await }
        };
        let prepared = write(MoodleWrite::PreparePrivateFiles, json!({})).await?;
        let draft = id_of(prepared.get("draftitemid"))
            .ok_or_else(|| TransportError::Uncertain("draft area".into()))?;
        write(
            MoodleWrite::DeleteDraftFiles,
            json!({ "draftitemid": draft, "files": [{ "filepath": "/", "filename": self.name }] }),
        )
        .await?;
        let updated =
            write(MoodleWrite::UpdatePrivateFiles, json!({ "draftitemid": draft })).await?;
        match updated.get("status").and_then(Value::as_bool) {
            Some(true) => Ok(()),
            _ => Err(TransportError::Rejected("private files".into())),
        }
    }
}
