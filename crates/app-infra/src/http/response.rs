//! What a host answered: a complete response, or its body read as it comes,
//! within a limit.

use super::NetError;
use crate::tasks::RuntimeTasks;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use url::Url;

/// Whether a status says the host is failing or busy rather than answering:
/// a timeout (408), a rate limit (429) or a server error (5xx). These are
/// retried after the host's backoff and count against its breaker; every
/// other status is the host's answer for the caller to read (RFC 9110,
/// RFC 6585). The one place clients decide this.
pub fn host_failing(status: u16) -> bool {
    matches!(status, 408 | 429 | 500..=599)
}

/// A complete response of any status. Redirects are returned, never followed.
#[derive(Clone, Debug)]
pub struct Response<H> {
    pub host: H,
    pub status: u16,
    pub url: Url,
    pub headers: reqwest::header::HeaderMap,
    pub body: bytes::Bytes,
}

impl<H> Response<H> {
    /// The raw `Location` value. It is never parsed: `moodlemobile://token=…`
    /// is not a URL, and a URL parser reads the token as its host.
    pub fn location(&self) -> Option<String> {
        self.headers
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    }

    /// Raw `Set-Cookie` values, in the order the response carried them.
    pub fn set_cookies(&self) -> Vec<String> {
        self.headers
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .map(str::to_owned)
            .collect()
    }

    pub fn content_type(&self) -> Option<String> {
        self.headers
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    }

    /// The body decoded with the `Content-Type` charset, UTF-8 when none is
    /// declared. A byte-order mark wins over the declaration, and malformed
    /// sequences become U+FFFD, as in a browser. An unknown charset is an
    /// error rather than a guess.
    pub fn text(&self) -> Result<String, NetError<H>> {
        let encoding = match self.content_type().as_deref().and_then(charset) {
            Some(label) => encoding_rs::Encoding::for_label(label.as_bytes())
                .ok_or_else(|| NetError::Invalid(format!("unsupported charset {label}")))?,
            None => encoding_rs::UTF_8,
        };
        let (text, _, _) = encoding.decode(&self.body);
        Ok(text.into_owned())
    }
}

/// The `charset` parameter of a `Content-Type` value.
fn charset(content_type: &str) -> Option<String> {
    content_type.split(';').skip(1).find_map(|parameter| {
        let (name, value) = parameter.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| value.trim().trim_matches('"').to_owned())
            .filter(|value| !value.is_empty())
    })
}

/// Collect a non-redirecting client's response without exposing its URL in errors.
pub async fn read_response_limited<H>(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, NetError<H>> {
    if response
        .content_length()
        .is_some_and(|size| size > limit as u64)
    {
        return Err(NetError::TooLarge);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| NetError::Stalled)? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err(NetError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// How much of a body was written.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BodyWritten {
    Whole,
    /// It passed the limit with the chunk that made it this many bytes,
    /// which was not written.
    TooLarge(u64),
}

/// Why a body was not written to its end.
#[derive(Debug)]
pub enum BodyError {
    /// The tasks it belongs to closed.
    Stopped,
    Read,
    Write(std::io::Error),
}

/// Writes the body of `response` to `out` as it comes, up to `limit` bytes,
/// until `tasks` closes. Its errors never expose the URL.
pub async fn write_body(
    response: &mut reqwest::Response,
    out: &mut (impl AsyncWrite + Unpin),
    limit: Option<u64>,
    tasks: &RuntimeTasks,
) -> Result<BodyWritten, BodyError> {
    let mut written = 0_u64;
    loop {
        let chunk = tokio::select! {
            _ = tasks.closed() => return Err(BodyError::Stopped),
            chunk = response.chunk() => chunk.map_err(|_| BodyError::Read)?,
        };
        let Some(chunk) = chunk else { break };
        written = written.saturating_add(chunk.len() as u64);
        if limit.is_some_and(|limit| written > limit) {
            return Ok(BodyWritten::TooLarge(written));
        }
        out.write_all(&chunk).await.map_err(BodyError::Write)?;
    }
    Ok(BodyWritten::Whole)
}

#[cfg(test)]
#[path = "../tests/net.rs"]
mod tests;
