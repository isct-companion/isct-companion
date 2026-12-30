//! A file on its way into the person's draft area.
use super::{
    errors::{answer, read_error, sent_error},
    MoodleWrite, TransportError, UploadFile,
};
use crate::{
    hosts::{Host, NetRequest},
    moodle::{client::lms_url, MoodleClient},
    session::Attempt,
};
use app_infra::http::{Body, Limits};
use reqwest::Method;
use serde_json::Value;
use std::time::Duration;

/// Uploads `file` into the draft area `draft`, or a new one for 0, and
/// answers the LMS's record of it, which may be a refusal.
pub(super) async fn upload_file(
    client: &MoodleClient,
    attempt: &Attempt,
    draft: u64,
    file: &UploadFile,
) -> Result<Value, TransportError> {
    let token = client.token(attempt).await.map_err(read_error)?;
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
    let boundary = format!("IsctCompanion{}", uuid::Uuid::new_v4().simple());
    let body = multipart(
        &boundary,
        &[
            ("token", token.expose()),
            ("filearea", "draft"),
            ("filepath", "/"),
            ("itemid", &draft.to_string()),
        ],
        &file.name,
        &contents,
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
            limits: upload_limits(file.bytes),
        })
        .await
        .map_err(sent_error)?;
    answer(attempt, &response)?
        .get_mut(0)
        .map(Value::take)
        .ok_or_else(|| TransportError::Uncertain("upload answer".into()))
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
