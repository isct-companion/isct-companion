//! In-app announcements: one file api.isctcomp.app serves (slotledger
//! `21m7nk`: isct-data-ops writes it to Workers KV, outside Isct-Data), read
//! while the app is in the foreground and on a refresh press, kept in one
//! cache row, and shown on Today as alerts (slotledger `44zhww`, `09vdww`,
//! `y5jw4j`, `gnba6h`; format 2 `61sha0`, closing `2hebq6`, the alert
//! `daaez9`).
//!
//! Format 2 is what isct-data-ops writes: each alert says how severe it is
//! and whether the person may close it. Until it is published Core reads
//! format 1, which ops keeps deriving from format 2 for older apps, and
//! reads its notices as closable alerts.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::{
    data::{DataError, WorkspaceChangeSource},
    net::NetError,
    plan::{Gated, KeyEnd, Lease},
    read_failure::ReadFailure,
    sync_state::{self, Commit, Dataset, Key, Outcome, RunOutcome},
};
use chrono::{DateTime, FixedOffset, Utc};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// The apps' run-time API, which serves the announcements and the iOS
/// version (`app_updates`). Builds up to
/// 1.4.2 read format 1 from GitHub's raw copy in Isct-Data instead, which ops
/// keeps writing while they are in use.
#[cfg(any(test, feature = "demo"))]
pub(crate) const HOST: &str = "api.isctcomp.app";
/// The file: a few KB, and a conditional GET answers 304 when it is
/// unchanged.
pub(crate) const URL: &str = "https://api.isctcomp.app/announcements/v2.json";
/// The format 1 file, read only while format 2 is not published (404).
pub(crate) const LEGACY_URL: &str = "https://api.isctcomp.app/announcements/v1.json";
/// The cache row the alerts are kept in, whichever file they came from.
const STORED: u32 = 2;
/// The longest file Core accepts.
const LIMIT: usize = 256 * 1024;

/// The shell's app version, which Core cannot know at build time: releases
/// stamp it into each native bundle.
pub(crate) use app_rules::announcements::{
    closing, next_boundary, parse, parse_version, view, Announcement, Format, RunningApp, DISMISSED,
};
pub use app_rules::announcements::{
    AnnouncementLink, AnnouncementSeverity, AnnouncementView, AnnouncementsView,
};

static APP_VERSION: OnceLock<(u64, u64, u64)> = OnceLock::new();

/// Records the running app's version (`1.4.0`) once at startup.
pub fn set_app_version(version: &str) {
    if let Some(version) = parse_version(version) {
        let _ = APP_VERSION.set(version);
    }
}

/// This build, as alerts are addressed to it.
pub(crate) fn running_app() -> RunningApp {
    RunningApp {
        platform: std::env::consts::OS,
        version: APP_VERSION.get().copied(),
    }
}

/// The dataset's one key. Its name is the one format 1 gave it, so devices
/// keep their freshness across the format change.
pub(crate) fn key() -> Key {
    Key::new(Dataset::Announcements, "v1")
}

/// The stored alerts; none before the first read.
pub(crate) fn stored(connection: &Connection) -> Result<Vec<Announcement>, DataError> {
    let data: Option<String> = connection
        .query_row(
            "SELECT data FROM announcements WHERE format=?1",
            [STORED],
            |row| row.get(0),
        )
        .optional()?;
    data.map_or(Ok(Vec::new()), |data| Ok(serde_json::from_str(&data)?))
}

/// Replaces the stored alerts. Returns 1 when they changed. The row format 1
/// was kept in before is dropped: nothing reads it.
pub(crate) fn store(
    transaction: &Transaction<'_>,
    announcements: &[Announcement],
) -> Result<usize, DataError> {
    transaction.execute("DELETE FROM announcements WHERE format<>?1", [STORED])?;
    let data = serde_json::to_string(announcements)?;
    let current: Option<String> = transaction
        .query_row(
            "SELECT data FROM announcements WHERE format=?1",
            [STORED],
            |row| row.get(0),
        )
        .optional()?;
    if current.as_deref() == Some(data.as_str()) {
        return Ok(0);
    }
    transaction.execute(
        "INSERT INTO announcements(format,data) VALUES(?1,?2)
         ON CONFLICT(format) DO UPDATE SET data=excluded.data",
        params![STORED, data],
    )?;
    Ok(1)
}

/// Closes only an active, addressed alert that may be closed. A later feed
/// can remove an alert without changing what the device closed.
pub(crate) fn dismissing(
    connection: &Connection,
    current: &serde_json::Value,
    id: &str,
    now: DateTime<Utc>,
) -> Result<Option<serde_json::Value>, DataError> {
    let alerts = stored(connection)?;
    Ok(closing(&alerts, current, id, now, running_app()))
}

/// How one GET ended.
enum Fetched {
    /// 304: the stored file is current.
    Unchanged,
    /// 404: the file is not published.
    Missing,
    File {
        etag: Option<String>,
        body: String,
    },
}

/// The raw host answers the file itself; a redirect is no answer Core
/// follows, and shows as `http-3xx`.
async fn fetch(url: &str, etag: Option<&str>) -> Result<Fetched, NetError> {
    let client = crate::net::client_builder()
        .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(crate::net::classify)?;
    let mut request = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json");
    if let Some(etag) = etag {
        request = request.header(reqwest::header::IF_NONE_MATCH, etag);
    }
    let response = request.send().await.map_err(crate::net::classify)?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Fetched::Unchanged);
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(Fetched::Missing);
    }
    if !status.is_success() {
        // `http-429` in the run's row is how a rate limit shows.
        return Err(NetError::Http(status.as_u16()));
    }
    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = crate::net::read_response_limited(response, LIMIT).await?;
    let body = String::from_utf8(bytes).map_err(|error| NetError::Invalid(error.to_string()))?;
    Ok(Fetched::File { etag, body })
}

/// The stored validator names the file it came from (`2 "etag"`), so a
/// format 1 ETag is never sent for the format 2 file or the other way round.
fn validator(format: Format, etag: &str) -> String {
    match format {
        Format::Current => format!("2 {etag}"),
        Format::Legacy => format!("1 {etag}"),
    }
}

fn etag_for(validator: Option<&str>, format: Format) -> Option<&str> {
    let prefix = match format {
        Format::Current => "2 ",
        Format::Legacy => "1 ",
    };
    validator.and_then(|validator| validator.strip_prefix(prefix))
}

fn http_end(status: u16, url: &str) -> KeyEnd {
    let error = NetError::Http(status);
    KeyEnd::failed((&error).into(), url, &error)
}

/// How the read of the format 2 file, then of format 1 while 2 is missing,
/// ended: the alerts when a file came, and the validator to keep.
async fn fetch_alerts(
    known: Option<&str>,
) -> Result<(Option<Vec<Announcement>>, Option<String>), KeyEnd> {
    for (format, url) in [(Format::Current, URL), (Format::Legacy, LEGACY_URL)] {
        let etag = etag_for(known, format);
        match fetch(url, etag).await {
            Ok(Fetched::Missing) => continue,
            Ok(Fetched::Unchanged) if etag.is_some() => {
                return Ok((None, known.map(str::to_owned)))
            }
            Ok(Fetched::Unchanged) => return Err(http_end(304, url)),
            Ok(Fetched::File { etag, body }) => {
                return match parse(&body, format) {
                    Ok(alerts) => Ok((Some(alerts), etag.map(|etag| validator(format, &etag)))),
                    Err(reason) => Err(KeyEnd::failed(ReadFailure::Parse, url, reason)),
                };
            }
            Err(error) => return Err(KeyEnd::failed((&error).into(), url, &error)),
        }
    }
    Err(http_end(404, URL))
}

/// Reads the leased announcements key: conditional GETs, then the alerts and
/// their freshness in one transaction.
pub(crate) async fn read(lease: &Lease) -> KeyEnd {
    let writer = lease.writer();
    let key = &lease.key;
    let known = writer.store().write(None, |transaction| {
        let state = sync_state::get(transaction, key)?;
        let has_cached_file = transaction
            .query_row(
                "SELECT 1 FROM announcements WHERE format=?1",
                [STORED],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        let validator = state
            .and_then(|state| state.validator)
            .filter(|_| has_cached_file);
        Ok::<_, DataError>(validator)
    });
    let known = match known {
        Ok(known) => known,
        Err(error) => return KeyEnd::failed(ReadFailure::Storage, URL, error),
    };
    let fetched = fetch_alerts(known.as_deref()).await;
    if lease.is_cancelled() {
        return KeyEnd::Cancelled { source: URL.into() };
    }
    let (announcements, validator) = match fetched {
        Ok(fetched) => fetched,
        Err(end) => return end,
    };
    let now = crate::clock::now();
    let written = writer.write(
        Some(WorkspaceChangeSource::ReferencePull),
        |transaction| -> Result<usize, DataError> {
            let (changed, outcome) = match &announcements {
                Some(announcements) => (store(transaction, announcements)?, RunOutcome::Complete),
                None => (0, RunOutcome::Unchanged),
            };
            sync_state::commit(
                transaction,
                key,
                Commit {
                    validator: validator.as_deref(),
                    outcome: Outcome::Complete,
                    message: None,
                },
                now,
            )?;
            sync_state::record_run(transaction, &lease.run_record(outcome, changed, URL, now))?;
            Ok(changed)
        },
    );
    match written {
        Ok(changed) => KeyEnd::Done { changed },
        Err(Gated::Stale) => KeyEnd::Stale,
        Err(Gated::Failed(error)) => KeyEnd::failed(ReadFailure::Storage, URL, error),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "tests/announcements.rs"]
mod tests;
