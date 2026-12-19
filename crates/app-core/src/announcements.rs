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
#[allow(unused_imports)] // Old paths until the layer cutover.
pub(crate) use app_jobs::public::ANNOUNCEMENTS_URL as URL;
#[allow(unused_imports)] // Old paths until the layer cutover.
pub(crate) use app_local::store::announcements::{key, running_app, store, STORED};
pub use app_local::store::announcements::{
    set_app_version, AnnouncementLink, AnnouncementSeverity, AnnouncementView, AnnouncementsView,
};
#[cfg(test)]
use app_rules::announcements::feed::Announcement;
#[allow(
    unused_imports,
    reason = "Keep the old path until the parallel crate moves land"
)]
pub(crate) use app_rules::announcements::{closing, RunningApp};
#[cfg(test)]
use chrono::{DateTime, Utc};
#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "tests/announcements.rs"]
mod tests;
