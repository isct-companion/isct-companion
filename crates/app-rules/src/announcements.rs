//! The app's announcements: what the published file may hold, in its two
//! formats, and which alerts a device shows when. Reading the file and keeping
//! it are the callers'.
use crate::text::locale::pick;
use crate::workspace::records::text;
use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// The app alerts may be addressed to: the platform it runs on, and its
/// version once the shell has told it.
#[derive(Clone, Copy, Debug)]
pub struct RunningApp {
    /// As Rust names it (`std::env::consts::OS`).
    pub platform: &'static str,
    pub version: Option<(u64, u64, u64)>,
}

/// Hosts a link may open: the school's and the app's own sites.
const LINK_HOSTS: [&str; 2] = ["isct.ac.jp", "isctcomp.app"];

/// The settings row that keeps the ids the person closed on this device.
/// It never syncs: each device closes what it shows, so a device never
/// drops a closing for a file it has not read yet. The name is the one
/// format 1's "acknowledge" button wrote, so what was answered stays closed.
pub const DISMISSED: &str = "answeredAnnouncements";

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
pub struct Text {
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
pub struct Announcement {
    pub(crate) id: String,
    pub severity: AnnouncementSeverity,
    pub(crate) starts_at: DateTime<FixedOffset>,
    pub ends_at: DateTime<FixedOffset>,
    pub title: Text,
    pub body: Text,
    /// Whether the person may close it; one that may not stays until `ends_at`.
    pub closable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) platforms: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) max_app_version: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub url: String,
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
    fn addressed(&self, app: RunningApp) -> bool {
        let platform = self
            .platforms
            .as_ref()
            .is_none_or(|list| list.iter().any(|platform| platform == app.platform));
        let versions = self.min_app_version.is_none() && self.max_app_version.is_none();
        // A bound Core cannot read addresses no version.
        let bound = |raw: &Option<String>, holds: &dyn Fn((u64, u64, u64)) -> bool| {
            raw.as_deref()
                .is_none_or(|raw| parse_version(raw).is_some_and(holds))
        };
        let version = versions
            || app.version.is_some_and(|running| {
                bound(&self.min_app_version, &|min| running >= min)
                    && bound(&self.max_app_version, &|max| running <= max)
            });
        platform && version
    }

    fn active_at(&self, now: DateTime<Utc>, app: RunningApp) -> bool {
        self.addressed(app) && self.starts_at <= now && now < self.ends_at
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
pub fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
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
pub enum Format {
    /// `announcements/v2`, what this build is written for.
    Current,
    /// `announcements/v1`, read until format 2 is published.
    Legacy,
}

/// The file's alerts, or why it is not one Core reads. A link to another
/// site is dropped; a malformed alert invalidates the file.
pub fn parse(body: &str, format: Format) -> Result<Vec<Announcement>, String> {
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
pub fn view(
    announcements: &[Announcement],
    workspace: &serde_json::Value,
    dismissed: &[String],
    now: DateTime<Utc>,
    app: RunningApp,
) -> AnnouncementsView {
    let locale = workspace
        .pointer("/settings/locale")
        .and_then(serde_json::Value::as_str);
    let mut current: Vec<_> = announcements
        .iter()
        .filter(|item| item.active_at(now, app) && !(item.closable && dismissed.contains(&item.id)))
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

pub fn next_boundary(
    announcements: &[Announcement],
    now: DateTime<Utc>,
    app: RunningApp,
) -> Option<DateTime<Utc>> {
    announcements
        .iter()
        .filter(|item| item.addressed(app))
        .flat_map(|item| [item.starts_at.to_utc(), item.ends_at.to_utc()])
        .filter(|at| *at > now)
        .min()
}

/// What is closed once `id` is closed too: only an active, addressed alert
/// that may be closed, and not twice.
pub fn closing(
    announcements: &[Announcement],
    closed: &serde_json::Value,
    id: &str,
    now: DateTime<Utc>,
    app: RunningApp,
) -> Option<serde_json::Value> {
    let mut ids = closed.as_array().cloned().unwrap_or_default();
    if ids.iter().any(|value| value.as_str() == Some(id))
        || !announcements
            .iter()
            .any(|item| item.id == id && item.closable && item.active_at(now, app))
    {
        return None;
    }
    ids.push(id.into());
    Some(ids.into())
}

#[cfg(test)]
#[path = "tests/announcements.rs"]
mod tests;
