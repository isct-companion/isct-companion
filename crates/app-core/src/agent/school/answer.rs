//! A school site's answer as an agent gets it: no cookie, no address that
//! carries a token, and a body cut or saved when it is large.
use crate::agent::AgentError;
use app_school::hosts::Response;
use base64::Engine as _;
use reqwest::header::{LOCATION, SET_COOKIE};
use schemars::JsonSchema;
use serde::Serialize;
use std::{
    io::Write as _,
    path::{Path, PathBuf},
};

/// Text answered inline, in bytes; the rest is cut.
const MAX_TEXT: usize = 1024 * 1024;
/// A binary answer inline as Base64; a larger one needs `saveAs`.
const MAX_INLINE_BINARY: usize = 1024 * 1024;
/// Where `saveAs` files go.
const SAVE_DIR: &str = "IsctCompanion-school-fetch";

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::agent) struct Exchanged {
    pub(super) status: u16,
    /// The URL that answered, after the redirects followed.
    pub(super) url: String,
    /// Each redirect followed, in order.
    pub(super) redirects: Vec<String>,
    /// Response headers in order, without Set-Cookie; a Location to a
    /// non-web scheme (an app launch carrying a token) is withheld.
    pub(super) headers: Vec<HeaderLine>,
    pub(super) body: BodyOut,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct HeaderLine {
    name: String,
    value: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum BodyOut {
    Empty,
    /// Decoded with the response's charset.
    Text {
        text: String,
        truncated: bool,
    },
    Base64 {
        data: String,
    },
    /// Written to `saveAs`.
    Saved {
        path: String,
        bytes: u64,
    },
    /// Binary and too large to answer inline: pass `saveAs`.
    TooLarge {
        bytes: u64,
    },
}

/// `name` in the save folder: a plain file name, not there yet.
pub(super) fn save_path(name: &str) -> Result<PathBuf, AgentError> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err("saveAs must be a plain file name".into());
    }
    let path = std::env::temp_dir().join(SAVE_DIR).join(name);
    if path.exists() {
        return Err(format!("{} already exists", path.display()).into());
    }
    Ok(path)
}

pub(super) fn header_lines(response: &Response) -> Vec<HeaderLine> {
    response
        .headers
        .iter()
        .filter(|(name, _)| *name != SET_COOKIE)
        .map(|(name, value)| {
            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
            HeaderLine {
                name: name.as_str().to_owned(),
                value: if *name == LOCATION {
                    shown_location(value)
                } else {
                    value
                },
            }
        })
        .collect()
}

/// A Location to a scheme other than http(s), such as the LMS app launch's
/// `moodlemobile://token=…`, carries a credential: it is withheld.
pub(in crate::agent) fn shown_location(value: String) -> String {
    let scheme = value
        .split_once(':')
        .map(|(scheme, _)| scheme)
        .filter(|scheme| !scheme.contains(['/', '?', '#']));
    match scheme {
        Some(scheme)
            if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") =>
        {
            format!("{scheme}:(withheld)")
        }
        _ => value,
    }
}

pub(super) fn body(response: &Response, save_to: Option<PathBuf>) -> Result<BodyOut, AgentError> {
    let bytes = &response.body;
    if let Some(path) = save_to {
        save(bytes, &path)?;
        return Ok(BodyOut::Saved {
            path: path.display().to_string(),
            bytes: bytes.len() as u64,
        });
    }
    if bytes.is_empty() {
        return Ok(BodyOut::Empty);
    }
    if is_textual(response) {
        if let Ok(mut text) = response.text() {
            let truncated = text.len() > MAX_TEXT;
            if truncated {
                let mut end = MAX_TEXT;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
            }
            return Ok(BodyOut::Text { text, truncated });
        }
    }
    if bytes.len() > MAX_INLINE_BINARY {
        return Ok(BodyOut::TooLarge { bytes: bytes.len() as u64 });
    }
    Ok(BodyOut::Base64 {
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

fn save(bytes: &[u8], path: &Path) -> Result<(), AgentError> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|error| format!("{}: {error}", folder.display()))?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(bytes))
        .map_err(|error| format!("{}: {error}", path.display()).into())
}

fn is_textual(response: &Response) -> bool {
    response.content_type().is_some_and(|content_type| {
        let content_type = content_type.to_ascii_lowercase();
        content_type.starts_with("text/")
            || ["json", "xml", "javascript", "html"]
                .iter()
                .any(|kind| content_type.contains(kind))
    })
}
