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
    plan::{Gated, KeyEnd, Lease},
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
/// Hosts a link may open: the school's and the app's own sites.
const LINK_HOSTS: [&str; 2] = ["isct.ac.jp", "isctcomp.app"];
/// The settings row that keeps the ids the person closed on this device.
/// It never syncs: each device closes what it shows, so a device never
/// drops a closing for a file it has not read yet. The name is the one
/// format 1's "acknowledge" button wrote, so what was answered stays closed.
pub(crate) const DISMISSED: &str = "answeredAnnouncements";

/// The shell's app version, which Core cannot know at build time: releases
/// stamp it into each native bundle.
static APP_VERSION: OnceLock<(u64, u64, u64)> = OnceLock::new();

/// Records the running app's version (`1.4.0`) once at startup.
pub fn set_app_version(version: &str) {
    if let Some(version) = parse_version(version) {
        let _ = APP_VERSION.set(version);
    }
}

/// The running app's version as the shell recorded it (`1.4.0`).
pub(crate) fn app_version() -> Option<String> {
    APP_VERSION
        .get()
        .map(|(major, minor, patch)| format!("{major}.{minor}.{patch}"))
}

/// The dataset's one key. Its name is the one format 1 gave it, so devices
/// keep their freshness across the format change.
pub(crate) fn key() -> Key {
    Key::new(Dataset::Announcements, "v1")
}

/// How an alert is drawn: its tint and leading icon. Shown most severe first.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum AnnouncementSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AnnouncementLink {
    pub url: String,
    pub label: String,
}

/// One alert on Today: a tinted container with the severity's icon, the
/// bold title, the body below it, an optional link, and a close button at
/// the far right when `closable`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AnnouncementView {
    pub id: String,
    pub severity: AnnouncementSeverity,
    pub title: String,
    pub body: String,
    pub closable: bool,
    pub action: Option<AnnouncementLink>,
}

/// The alerts to show now, in order: active, addressed to this build, and
/// not closed on this device.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AnnouncementsView {
    pub items: Vec<AnnouncementView>,
}

/// An announcement's words: English, which every app can show, and Japanese
/// and Chinese for apps set to those languages. Unlike school data, the
/// maintainers write these, so they follow the app's own language
/// (`settings.locale`), not the school-content language.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Text {
    pub(crate) en: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) zh: Option<String>,
}

impl Text {
    /// The text in the app's language, or English when it has none.
    fn pick(&self, locale: Option<&str>) -> &str {
        let chosen = match locale {
            Some("ja") => self.ja.as_deref(),
            Some("zh") => self.zh.as_deref(),
            _ => None,
        };
        chosen
            .filter(|text| !text.trim().is_empty())
            .unwrap_or(&self.en)
    }

    /// Whether the fallback every app relies on is there.
    fn present(&self) -> bool {
        !self.en.trim().is_empty()
    }
}

/// One alert as format 2 publishes it, and as the cache row keeps it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Announcement {
    pub(crate) id: String,
    pub(crate) severity: AnnouncementSeverity,
    pub(crate) starts_at: DateTime<FixedOffset>,
    pub(crate) ends_at: DateTime<FixedOffset>,
    pub(crate) title: Text,
    pub(crate) body: Text,
    /// Whether the person may close it; one that may not stays until `ends_at`.
    pub(crate) closable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) action: Option<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) platforms: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) max_app_version: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Link {
    pub(crate) url: String,
    pub(crate) label: Text,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    format_version: u32,
    announcements: Vec<Announcement>,
}

/// Format 1's level: `important` was the prominent one.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum LegacyLevel {
    Info,
    Important,
}

/// One notice as format 1 publishes it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyAnnouncement {
    id: String,
    level: LegacyLevel,
    starts_at: DateTime<FixedOffset>,
    expires_at: DateTime<FixedOffset>,
    title: Text,
    body: Text,
    #[serde(default)]
    platforms: Option<Vec<String>>,
    #[serde(default)]
    min_app_version: Option<String>,
    #[serde(default)]
    max_app_version: Option<String>,
    #[serde(default)]
    link: Option<Link>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyFile {
    format_version: u32,
    announcements: Vec<LegacyAnnouncement>,
}

impl From<LegacyAnnouncement> for Announcement {
    /// A format 1 notice could always be acknowledged, so it is closable.
    fn from(item: LegacyAnnouncement) -> Self {
        Self {
            id: item.id,
            severity: match item.level {
                LegacyLevel::Info => AnnouncementSeverity::Info,
                LegacyLevel::Important => AnnouncementSeverity::Warning,
            },
            starts_at: item.starts_at,
            ends_at: item.expires_at,
            title: item.title,
            body: item.body,
            closable: true,
            action: item.link,
            platforms: item.platforms,
            min_app_version: item.min_app_version,
            max_app_version: item.max_app_version,
        }
    }
}

impl Announcement {
    /// Whether this build is one the announcement is for.
    fn addressed(&self) -> bool {
        let platform = self
            .platforms
            .as_ref()
            .is_none_or(|list| list.iter().any(|platform| platform == std::env::consts::OS));
        let versions = self.min_app_version.is_none() && self.max_app_version.is_none();
        // A bound Core cannot read addresses no version.
        let bound = |raw: &Option<String>, holds: &dyn Fn((u64, u64, u64)) -> bool| {
            raw.as_deref()
                .is_none_or(|raw| parse_version(raw).is_some_and(holds))
        };
        let version = versions
            || APP_VERSION.get().is_some_and(|running| {
                bound(&self.min_app_version, &|min| *running >= min)
                    && bound(&self.max_app_version, &|max| *running <= max)
            });
        platform && version
    }

    fn active_at(&self, now: DateTime<Utc>) -> bool {
        self.addressed() && self.starts_at <= now && now < self.ends_at
    }

    fn view(&self, locale: Option<&str>) -> AnnouncementView {
        let text = |text: &Text| text.pick(locale).to_owned();
        AnnouncementView {
            id: self.id.clone(),
            severity: self.severity,
            title: text(&self.title),
            body: text(&self.body),
            closable: self.closable,
            action: self.action.as_ref().map(|link| AnnouncementLink {
                url: link.url.clone(),
                label: text(&link.label),
            }),
        }
    }
}

/// `1.4.0`: exactly three numbers. Releases carry no suffix.
fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
    let mut parts = raw.trim().split('.').map(|part| part.parse::<u64>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

fn allowed_link(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str().is_some_and(|host| {
                let host = host.to_ascii_lowercase();
                LINK_HOSTS
                    .iter()
                    .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
            })
    })
}

/// Which file a body is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    /// `announcements/v2`, what this build is written for.
    Current,
    /// `announcements/v1`, read until format 2 is published.
    Legacy,
}

/// The file's alerts, or why it is not one Core reads. A link to another
/// site is dropped; a malformed alert invalidates the file.
pub(crate) fn parse(body: &str, format: Format) -> Result<Vec<Announcement>, String> {
    let (version, expected, announcements) = match format {
        Format::Current => {
            let file: File = serde_json::from_str(body).map_err(|error| error.to_string())?;
            (file.format_version, 2, file.announcements)
        }
        Format::Legacy => {
            let file: LegacyFile = serde_json::from_str(body).map_err(|error| error.to_string())?;
            let items = file.announcements.into_iter().map(Into::into).collect();
            (file.format_version, 1, items)
        }
    };
    if version != expected {
        return Err(format!("format {version} is not {expected}"));
    }
    validated(announcements)
}

fn validated(mut announcements: Vec<Announcement>) -> Result<Vec<Announcement>, String> {
    let mut seen = std::collections::HashSet::new();
    for item in &mut announcements {
        if item.id.trim().is_empty()
            || !seen.insert(item.id.clone())
            || item.starts_at >= item.ends_at
            || !item.title.present()
            || !item.body.present()
            || item.platforms.as_ref().is_some_and(|platforms| {
                platforms.is_empty()
                    || platforms.iter().any(|platform| {
                        !matches!(platform.as_str(), "macos" | "windows" | "ios" | "android")
                    })
            })
            || item
                .min_app_version
                .as_ref()
                .is_some_and(|raw| parse_version(raw).is_none())
            || item
                .max_app_version
                .as_ref()
                .is_some_and(|raw| parse_version(raw).is_none())
            || matches!(
                (
                    item.min_app_version.as_deref().and_then(parse_version),
                    item.max_app_version.as_deref().and_then(parse_version),
                ),
                (Some(min), Some(max)) if min > max
            )
        {
            return Err(format!("invalid announcement {}", item.id));
        }
        if item
            .action
            .as_ref()
            .is_some_and(|link| !allowed_link(&link.url) || !link.label.present())
        {
            item.action = None;
        }
    }
    Ok(announcements)
}

/// The alerts to show at the real wall time: most severe first, then the
/// newest. A closed alert stays closed; one that may not be closed shows
/// even if an earlier file let the person close it.
pub(crate) fn view(
    announcements: &[Announcement],
    workspace: &serde_json::Value,
    dismissed: &[String],
    now: DateTime<Utc>,
) -> AnnouncementsView {
    let locale = workspace
        .pointer("/settings/locale")
        .and_then(serde_json::Value::as_str);
    let mut current: Vec<_> = announcements
        .iter()
        .filter(|item| item.active_at(now) && !(item.closable && dismissed.contains(&item.id)))
        .collect();
    current.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then(b.starts_at.cmp(&a.starts_at))
            .then(a.id.cmp(&b.id))
    });
    AnnouncementsView {
        items: current.into_iter().map(|item| item.view(locale)).collect(),
    }
}

pub(crate) fn next_boundary(
    announcements: &[Announcement],
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    announcements
        .iter()
        .filter(|item| item.addressed())
        .flat_map(|item| [item.starts_at.to_utc(), item.ends_at.to_utc()])
        .filter(|at| *at > now)
        .min()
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
    let mut ids = current.as_array().cloned().unwrap_or_default();
    if ids.iter().any(|value| value.as_str() == Some(id))
        || !stored(connection)?
            .iter()
            .any(|item| item.id == id && item.closable && item.active_at(now))
    {
        return Ok(None);
    }
    ids.push(id.into());
    Ok(Some(ids.into()))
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
async fn fetch(url: &str, etag: Option<&str>) -> Result<Fetched, String> {
    let kind = |error: reqwest::Error| crate::net::classify(error).kind();
    let client = crate::net::client_builder()
        .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(kind)?;
    let mut request = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json");
    if let Some(etag) = etag {
        request = request.header(reqwest::header::IF_NONE_MATCH, etag);
    }
    let response = request.send().await.map_err(kind)?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Fetched::Unchanged);
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(Fetched::Missing);
    }
    if !status.is_success() {
        // `http-429` in the run's row is how a rate limit shows.
        return Err(format!("http-{}", status.as_u16()));
    }
    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = crate::net::read_response_limited(response, LIMIT)
        .await
        .map_err(|error| error.kind())?;
    let body = String::from_utf8(bytes).map_err(|_| "parse".to_string())?;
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
            Ok(Fetched::Unchanged) => return Err(KeyEnd::failed("http-304", url)),
            Ok(Fetched::File { etag, body }) => {
                return match parse(&body, format) {
                    Ok(alerts) => Ok((Some(alerts), etag.map(|etag| validator(format, &etag)))),
                    Err(reason) => Err(KeyEnd::failed_because("parse", url, &reason)),
                };
            }
            Err(kind) => return Err(KeyEnd::failed(kind, url)),
        }
    }
    Err(KeyEnd::failed("http-404", URL))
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
        Err(_) => return KeyEnd::failed("storage", URL),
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
            sync_state::record_run(
                transaction,
                &lease.run_record(outcome, changed, URL, None, now),
            )?;
            Ok(changed)
        },
    );
    match written {
        Ok(changed) => KeyEnd::Done { changed },
        Err(Gated::Stale) => KeyEnd::Stale,
        Err(Gated::Failed(_)) => KeyEnd::failed("storage", URL),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "tests/announcements.rs"]
mod tests;
