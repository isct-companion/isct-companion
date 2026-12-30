//! A file on its way into the person's draft area.
use super::{
    errors::{answer, read_error, sent_error},
    MoodleWrite, TransportError, UploadFile,
};
use crate::{
    hosts::{Host, NetRequest},
    moodle::{
        client::lms_url,
        fields::{id, text},
        MoodleClient,
    },
    session::Attempt,
};
use app_infra::http::{Body, Limits};
use reqwest::Method;
use serde_json::Value;
use std::time::Duration;

/// What the LMS says of one uploaded file.
pub(super) enum Uploaded {
    /// It took the file into draft area `draft`, as far as its record says.
    Stored {
        /// The name it keeps it under, which the submission service checks.
        #[cfg(feature = "agent")]
        name: Option<String>,
        draft: Option<u64>,
    },
    /// It refused the file: its code, and its reason in words if it gave one.
    Refused {
        code: String,
        reason: Option<String>,
    },
}

impl Uploaded {
    fn parse(record: &Value) -> Self {
        let string = |key: &str| text(record, key).map(str::to_owned);
        match string("errortype") {
            Some(code) => Self::Refused { code, reason: string("error") },
            None => Self::Stored {
                #[cfg(feature = "agent")]
                name: string("filename"),
                draft: id(record, "itemid"),
            },
        }
    }
}

/// Uploads `file` into the draft area `draft`, or a new one for 0.
pub(super) async fn upload_file(
    client: &MoodleClient,
    attempt: &Attempt,
    draft: u64,
    file: &UploadFile,
) -> Result<Uploaded, TransportError> {
    let token = client.token(attempt).await.map_err(read_error)?;
    let contents = read_unchanged(file).await?;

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
        .get(0)
        .map(Uploaded::parse)
        .ok_or_else(|| TransportError::Uncertain("upload answer".into()))
}

/// The file's content, while it is the file that was chosen.
async fn read_unchanged(file: &UploadFile) -> Result<Vec<u8>, TransportError> {
    let not_sent = |error: std::io::Error| TransportError::NotSent(error.to_string());
    // The path was checked when the file was chosen; a link put there
    // since is not followed.
    let kind = tokio::fs::symlink_metadata(&file.path)
        .await
        .map_err(not_sent)?;
    if !kind.is_file() {
        return Err(TransportError::NotSent("not a file".into()));
    }
    let contents = tokio::fs::read(&file.path).await.map_err(not_sent)?;
    if contents.len() as u64 != file.bytes {
        return Err(TransportError::NotSent("the snapshot changed".into()));
    }
    Ok(contents)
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
