//! The school sync job: which keys there are, which are due and why one
//! waits, and the executors that read a leased LMS or 教務Web key. Not when a
//! key runs or whether its result may land (`super::engine`).
pub(crate) mod freshness;
pub(crate) mod holds;
pub(crate) mod inputs;
mod intents;
pub(crate) mod keys;
mod kyomu;
mod lms;
pub(crate) mod planner;
mod reads;
mod sessions;

pub use holds::{Credential, Held};
pub use inputs::READS;
pub use intents::{Hint, Scope, View};
pub use keys::Lane;
pub(crate) use kyomu::read_kyomu_page;
pub use kyomu::IngestState;
pub(crate) use lms::read_lms_key;
#[cfg(all(test, not(feature = "demo")))]
pub(crate) use lms::via;
pub(crate) use reads::{CommitTo, Gated, KeyEnd, Landed, LeaseWriter, Run, Unlanded};
pub(crate) use sessions::credentials;
#[cfg(test)]
pub(crate) use sessions::net_end;
pub use sessions::SchoolReaders;
