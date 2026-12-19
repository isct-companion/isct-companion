//! Whether the school can be reached: the network a shell reports, and what an
//! account that cannot read now waits for.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The network a shell reports.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "SyncNetwork"))]
#[serde(rename_all = "kebab-case")]
pub enum Network {
    Offline,
    Wifi,
    Cellular,
    Unknown,
}

/// What lets an account's waiting reads go on. Waiting for the network is
/// not one of them (`RunError::Offline`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AccountWait {
    /// The person: no credentials, the school refused them or wants its own
    /// page, or a sign-out is pending. Until the credentials change, or the
    /// person's Retry or Connect.
    Person,
    /// The account signs in no earlier than `until`.
    Paused {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        until: DateTime<Utc>,
    },
}
