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

#[cfg(test)]
pub(crate) use crate::jobs::public::announcements::URL;
use crate::{
    data::DataError,
    sync_state::{Dataset, Key},
};
use app_rules::announcements::feed::{parse_version, Announcement};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::sync::OnceLock;

pub(crate) use app_rules::announcements::{closing, RunningApp};
pub use app_rules::announcements::{
    AnnouncementLink, AnnouncementSeverity, AnnouncementView, AnnouncementsView,
};

/// The cache row the alerts are kept in, whichever file they came from.
pub(crate) const STORED: u32 = 2;

/// The shell's app version, which Core cannot know at build time: releases
/// stamp it into each native bundle.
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "tests/announcements.rs"]
mod tests;
