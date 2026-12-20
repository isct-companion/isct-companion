//! Files by their names alone: what a downloaded file or a course folder is
//! called on disk, and how a shell shows one. Reading a file is the caller's.
pub mod names;
pub mod submission;
pub mod viewer;

/// What to do when the system refuses a write into the course folder. On
/// Windows that is usually Controlled folder access, which guards Documents
/// against apps it does not trust yet.
#[cfg(windows)]
pub const COURSE_FOLDER_DENIED: &str = "Windows blocked writing to the course folder. If Controlled folder access is on (Windows Security > Virus & threat protection > Ransomware protection), allow IsctCompanion there, or choose another course folder in Settings.";
#[cfg(not(windows))]
pub const COURSE_FOLDER_DENIED: &str = "The system blocked writing to the course folder. Check its permissions, or choose another course folder in Settings.";
