//! Fetch public data and app releases without using school accounts.
pub(crate) mod announcements;
mod boundary;
pub mod references;
pub(crate) mod subscriptions;
pub mod syllabus;
pub mod updates;

pub use boundary::AnnouncementBoundary;
