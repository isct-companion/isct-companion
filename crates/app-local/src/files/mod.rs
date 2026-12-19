//! Owns the person's files and cached downloads on disk, leaving transfers to the caller.
pub mod file_preview;

pub mod storage;

pub mod materials;

pub mod notes;

pub mod course_files;

#[cfg(feature = "desktop-workspaces")]
pub mod workspaces;
