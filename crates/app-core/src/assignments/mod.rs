//! One assignment in the person's hands: its workspace folder, the files
//! handed to its LMS draft page, and the writes that submit or withdraw it.
//! What the LMS lists is `app_jobs`'s to read, and marks on an assignment are
//! `workspace` intents.

pub(crate) mod hand_in;

#[cfg(feature = "desktop-workspaces")]
pub(crate) mod workspaces;

#[cfg(feature = "agent")]
pub(crate) mod submissions;

#[cfg(feature = "agent")]
pub(crate) mod submission_reads;
