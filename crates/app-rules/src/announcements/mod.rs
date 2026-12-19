//! The app's announcements: which alerts a device shows when. Reading the
//! published file ([`feed`]) and keeping it are the callers'.
use chrono::{DateTime, Utc};
use feed::{parse_version, Announcement, Text};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

pub mod feed;

/// The app alerts may be addressed to: the platform it runs on, and its
/// version once the shell has told it.
#[derive(Clone, Copy, Debug)]
pub struct RunningApp {
    /// As Rust names it (`std::env::consts::OS`).
    pub platform: &'static str,
    pub version: Option<(u64, u64, u64)>,
}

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
#[path = "../tests/announcements.rs"]
mod tests;
