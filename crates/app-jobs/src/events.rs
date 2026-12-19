//! Changes published by background work, independent of the shell event bridge.
use crate::cloud::SyncState;
use crate::engine::WakeDirective;
use crate::public::updates::AppUpdate;
pub use crate::school::IngestState;
use crate::status::SyncSnapshot;

use app_rules::school::site::SchoolSite;
use serde::{Deserialize, Serialize};

/// One extractor result. The wire contract is shared by desktop and mobile.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IngestOutcome {
    pub site: SchoolSite,
    pub kind: String,
    pub state: IngestState,
    pub changed: usize,
    pub message: String,
}

pub enum JobEvent {
    SchoolIngest(IngestOutcome),
    SyncSnapshot(SyncSnapshot),
    WakeDirective(WakeDirective),
    CloudSyncState(SyncState),
    AppUpdate(AppUpdate),
}

pub type JobEvents = std::sync::Arc<dyn Fn(JobEvent) + Send + Sync>;
