//! The old path of school ingest results and the school page declarations.
pub use app_jobs::events::{IngestOutcome, IngestState};
#[cfg(feature = "ts")]
use ts_rs::TS;

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    vec![
        crate::contracts::SchoolPageAvailabilityState::decl(cfg),
        crate::contracts::SchoolPageAvailability::decl(cfg),
    ]
}
