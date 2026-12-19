//! The stored facts one evaluation plans from.
use app_local::ingest::lms::StoredLmsCourse;
use app_rules::freshness::{Due, Key, KeyState};
use app_rules::workspace::changes::WorkspaceChange;
use app_school::session::auth::SchoolAuthProfile;
use chrono::{DateTime, Utc};
use std::collections::HashMap;

/// The changes [`Inputs`] is loaded from that another part of Core commits:
/// the cellular switch, the term and study profile, and the followed
/// datasets. What the sync's own reads commit it plans from as they end.
pub const READS: [WorkspaceChange; 2] = [WorkspaceChange::Settings, WorkspaceChange::Subscriptions];

/// One reference file the person follows.
#[derive(Clone, Debug)]
pub(crate) struct ReferenceWatch {
    pub(crate) key: Key,
    pub(crate) index_url: String,
    /// `references::reference_due`: the validator and held-version
    /// rules of public files on top of `sync_state::due`.
    pub(crate) due: Due,
    /// When a reference that is fresh now goes stale.
    pub(crate) stale_at: Option<DateTime<Utc>>,
}

/// Stored facts, read once per evaluation on a blocking worker.
#[derive(Clone, Debug, Default)]
pub(crate) struct Inputs {
    pub(crate) states: HashMap<Key, KeyState>,
    pub(crate) courses: Vec<StoredLmsCourse>,
    /// Saved credentials exist, so Core reads the account's data on its own.
    pub(crate) science_configured: bool,
    pub(crate) tokyo_configured: bool,
    pub(crate) allow_cellular: bool,
    pub(crate) references: Vec<ReferenceWatch>,
    /// Every official dataset the person can follow, for its status row.
    pub(crate) subscriptions: Vec<app_rules::freshness::reference::Subscription>,
}

impl Inputs {
    pub(crate) fn configured(&self, profile: SchoolAuthProfile) -> bool {
        match profile {
            SchoolAuthProfile::Science => self.science_configured,
            SchoolAuthProfile::TokyoTech => self.tokyo_configured,
        }
    }

    pub(super) fn course(&self, id: u64) -> Option<&StoredLmsCourse> {
        self.courses.iter().find(|course| course.id == id)
    }
}
