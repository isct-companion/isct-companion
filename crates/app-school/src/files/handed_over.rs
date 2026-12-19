//! Files a school page hands over to be saved: what the shell asks for, what
//! Core answers, and the name the file is saved under. The download itself is
//! `Downloader::save_school_file`.

use app_rules::files::names::{safe_name, split_extension};
use percent_encoding::percent_decode;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use url::Url;

/// A staged file the shell never collected (the app was killed between
/// Core's save and the shell's move) is removed after this long.
const STALE_STAGED: Duration = Duration::from_secs(24 * 60 * 60);

/// What a school page handed over: its URL, the page that linked it (sent as
/// the Referer to that page's own host) and what the engine read from the
/// response before handing it over.
#[derive(Clone, Debug, Default)]
pub struct SchoolFileRequest {
    pub url: String,
    pub referer: Option<String>,
    pub content_disposition: Option<String>,
    pub mime_type: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SchoolFile {
    /// Saved at `path` in the staging directory, under `name`.
    Saved {
        path: PathBuf,
        name: String,
        mime_type: String,
        /// How the shells show it (`file_preview`), for one that opens it in
        /// the app once saved (Android, whose web view shows no PDF).
        viewer: app_rules::files::viewer::Viewer,
    },
    /// Not on a school host: Core fetches only school files, so the shell
    /// hands it to the system browser.
    External { url: String },
}

/// The name a school file is saved under. The response's
/// `Content-Disposition` names it whatever its type (`inline` included, as
/// Chrome saves it), RFC 6266 `filename*` over `filename`; otherwise the last
/// path segment of `url`, with the extension `mime_type` calls for.
pub(crate) fn file_name(disposition: Option<&[u8]>, url: &Url, mime_type: Option<&str>) -> String {
    let mime = mime_type
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if let Some(name) = disposition.and_then(disposition_name) {
        return safe_name(&name, &mime);
    }
    let segment = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .unwrap_or("");
    let decoded = percent_decode(segment.as_bytes()).decode_utf8_lossy();
    let name = match extensions(&mime) {
        Some(known) => {
            let (stem, extension) = split_extension(&decoded);
            let extension = extension.trim_start_matches('.');
            if known
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
            {
                decoded.into_owned()
            } else if stem.is_empty() {
                format!("download.{}", known[0])
            } else {
                format!("{stem}.{}", known[0])
            }
        }
        None => decoded.into_owned(),
    };
    safe_name(&name, &mime)
}

/// The filename a `Content-Disposition` value gives, if any. Header bytes
/// that are not UTF-8 are read as Latin-1, as HTTP defines them.
///
/// Parsed here rather than with the `content_disposition` crate: that crate
/// lets `filename` win over `filename*`, the reverse of RFC 6266, and panics
/// on some malformed values.
fn disposition_name(value: &[u8]) -> Option<String> {
    let text = match std::str::from_utf8(value) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(value).0.into_owned(),
    };
    let mut plain = None;
    let mut extended = None;
    for (name, value) in parameters(&text) {
        match name.as_str() {
            "filename*" => extended = extended.or_else(|| extended_value(&value)),
            "filename" => plain = plain.or(Some(value)),
            _ => {}
        }
    }
    extended
        .or_else(|| plain.map(|value| percent_decoded(&value)))
        .filter(|name| !name.trim().is_empty())
}

/// `name=value` parameters after the disposition type, names lowercased and
/// quoted strings unescaped.
fn parameters(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = match text.split_once(';') {
        Some((_, rest)) => rest,
        None => return found,
    };
    loop {
        let Some((name, after)) = rest.split_once('=') else {
            return found;
        };
        let name = name.trim().to_ascii_lowercase();
        let after = after.trim_start();
        let (value, next) = if let Some(quoted) = after.strip_prefix('"') {
            let mut value = String::new();
            let mut characters = quoted.char_indices();
            let mut end = quoted.len();
            while let Some((index, character)) = characters.next() {
                match character {
                    '\\' => {
                        if let Some((_, escaped)) = characters.next() {
                            value.push(escaped);
                        }
                    }
                    '"' => {
                        end = index + 1;
                        break;
                    }
                    character => value.push(character),
                }
            }
            let tail = &quoted[end..];
            (value, tail.split_once(';').map_or("", |(_, next)| next))
        } else {
            match after.split_once(';') {
                Some((value, next)) => (value.trim().to_owned(), next),
                None => (after.trim().to_owned(), ""),
            }
        };
        found.push((name, value));
        if next.is_empty() {
            return found;
        }
        rest = next;
    }
}

/// An RFC 8187 `charset'language'value`, in UTF-8 or Latin-1.
fn extended_value(value: &str) -> Option<String> {
    let mut parts = value.splitn(3, '\'');
    let charset = parts.next()?.trim();
    let _language = parts.next()?;
    let bytes: Vec<u8> = percent_decode(parts.next()?.as_bytes()).collect();
    if charset.eq_ignore_ascii_case("utf-8") {
        String::from_utf8(bytes).ok()
    } else if charset.eq_ignore_ascii_case("iso-8859-1") {
        Some(encoding_rs::WINDOWS_1252.decode(&bytes).0.into_owned())
    } else {
        None
    }
}

/// A plain `filename` some servers percent-encode; kept as sent unless it
/// decodes to UTF-8.
fn percent_decoded(value: &str) -> String {
    if !value.contains('%') {
        return value.to_owned();
    }
    percent_decode(value.as_bytes())
        .decode_utf8()
        .map_or_else(|_| value.to_owned(), |decoded| decoded.into_owned())
}

/// Extensions for the types school sites serve, the usual one first. A short
/// table instead of `mime_guess`, whose reverse lookup has no preferred
/// extension per type.
fn extensions(mime: &str) -> Option<&'static [&'static str]> {
    Some(match mime {
        "application/pdf" => &["pdf"],
        "application/zip" | "application/x-zip-compressed" => &["zip"],
        "application/msword" => &["doc"],
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => &["docx"],
        "application/vnd.ms-excel" => &["xls"],
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => &["xlsx"],
        "application/vnd.ms-powerpoint" => &["ppt"],
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => &["pptx"],
        "text/plain" => &["txt"],
        "text/csv" => &["csv"],
        "image/png" => &["png"],
        "image/jpeg" => &["jpg", "jpeg"],
        "image/gif" => &["gif"],
        "video/mp4" => &["mp4"],
        _ => return None,
    })
}

/// Removes what an earlier process left in the staging directory: files the
/// shell never collected and partial downloads, once they are a day old.
pub(crate) fn sweep_staging(directory: &Path) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let stale = entry.file_type().is_ok_and(|kind| kind.is_file())
            && entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age > STALE_STAGED);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
#[path = "../tests/school__files__handed_over.rs"]
mod tests;
