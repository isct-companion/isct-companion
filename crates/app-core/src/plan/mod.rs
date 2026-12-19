//! The old path of the plan engine and its jobs (`crate::jobs`), and the
//! school facts its wire types carry.
#[cfg(feature = "ts")]
pub use crate::jobs::status::declarations;
pub(crate) use crate::jobs::{
    engine::Duty,
    school::{Gated, KeyEnd, Lease, SchoolReaders},
    sync::{PlanEngine, PlanHints},
};
#[cfg(feature = "agent")]
pub(crate) use crate::jobs::{
    school::{holds::Credential, keys::Lane},
    sync::{ReadRefused, ReadRequest},
};
pub use crate::{
    jobs::{
        engine::{BackgroundRequest, BackgroundWork, OpportunityEnd, Priority, WakeDirective},
        school::{Held, Hint, Scope, View},
        status::{
            DataState, DataStatus, Label, ReferenceStatus, RetryPlan, RunView, SourceView,
            SyncAttention, SyncAttentionProblem, SyncFailure, SyncSnapshot, SyncWork,
        },
    },
    reset::{ResetReport, ResetScope},
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The longest one key may take, from its start, sign-in included. A key
/// over it fails as `timeout`; a reset waits at most this long for commits
/// in progress.
pub(crate) const KEY_DEADLINE: std::time::Duration = std::time::Duration::from_secs(3 * 60);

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
/// `Held::Offline`.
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
