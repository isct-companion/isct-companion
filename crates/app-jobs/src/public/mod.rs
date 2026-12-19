//! Fetch public data and app releases without using school accounts.
pub(crate) mod announcements;
mod boundary;
pub mod references;
pub(crate) mod subscriptions;
pub mod updates;

pub use announcements::URL as ANNOUNCEMENTS_URL;
pub use boundary::AnnouncementBoundary;
