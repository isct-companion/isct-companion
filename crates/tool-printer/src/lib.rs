//! The campus printer, a Kyocera ECOSYS P8060cdn at
//! lpd://172.20.83.212/kyocera, which bills each job to the student ID in
//! the LPD user field. That field is not authenticated: this crate only
//! keeps it well formed, and that the ID is the person's own is Core's
//! decision (`app_core::campus_printer`).
//!
//! This crate holds the printer's address and the student ID's format.
//! On macOS it prepares a CUPS queue with `lpadmin` arguments and a PPD.
//! On Windows, Android and iOS it sends documents through LPD with a PJL
//! header. On both desktops it asks the system whether it has the app's queue.
//! Ported from InstitutePrinter's `master` (CUPS) and `cross-platform` branches.

mod endpoint;
mod student_id;

/// Page selection for the phones and its host-side tests.
#[cfg(any(test, target_os = "android", target_os = "ios"))]
pub mod pages;

#[cfg(target_os = "macos")]
pub mod cups;

#[cfg(any(windows, target_os = "android", target_os = "ios"))]
pub mod document;
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
pub mod lpd;
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
pub mod pjl;
#[cfg(windows)]
pub mod spooler;

pub use endpoint::ADDRESS;
pub use student_id::StudentId;

#[cfg(test)]
#[path = "tests/student_id.rs"]
mod student_id_tests;
