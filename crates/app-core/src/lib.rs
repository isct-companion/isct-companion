//! What happens because the person asked, and the wiring: the [`Core`] object
//! an entry holds, the changes and reads a page asks it for, and the features
//! that stay whole here (past exams, the campus map, the campus printer).
//!
//! The entries (`app-ffi`, the desktop, `isctcomp`) depend on this crate alone
//! of the layer crates. What they may name is the public modules below: a
//! feature's own module, and for what lives in a lower crate the lists in
//! [`surface`], item by item. Code in here never goes through those lists: it
//! names an item at its home.
//!
//! No SQL, school protocol or scheduling belongs here (`app-local`,
//! `app-school`, `app-jobs`); `yarn core:layers` checks the directions.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable
    )
)]

// Lowest first: a module uses only those above it. The blank lines keep
// rustfmt from sorting them.
pub mod about;

#[cfg(feature = "os-vault")]
pub mod os_vault;

pub mod exam_share;

#[cfg(feature = "campus-map")]
pub mod campus_map;

pub mod events;

mod read_models;

mod widgets;

mod course_files;

mod assignments;

pub mod workspace;

pub mod saved_secrets;

pub mod reset;

#[cfg(any(feature = "agent", feature = "ts"))]
pub mod account_setup;
#[cfg(any(feature = "agent", feature = "ts"))]
pub mod presentation;

#[cfg(feature = "agent")]
mod agent_access;

mod facade;

#[cfg(feature = "campus-printer")]
pub mod campus_printer;

#[cfg(feature = "campus-vpn")]
pub mod campus_vpn;

#[cfg(feature = "campus-wifi")]
pub use app_school::wifi as campus_wifi;

#[cfg(feature = "operations")]
pub mod operations;

#[cfg(feature = "agent")]
pub mod agent;

// The demo scene exists only in a debug build of the separate demo app; a
// release build that asks for it does not compile.
#[cfg(all(feature = "demo", not(debug_assertions)))]
compile_error!("the `demo` feature is for debug builds only");
#[cfg(feature = "demo")]
pub mod demo;

#[cfg(feature = "ts")]
pub mod ts_export;

mod surface;

pub use facade::Core;
pub use surface::{
    cloud, error, files, hand_in, ports, process, school, store, sync, updates, views,
};

/// Whether this Core is the demo scene's. Each shell asserts at compile time
/// that it matches its own `demo` feature, so Cargo cannot switch the scene
/// on in Core alone (its clock and school gates) under a normal app's data.
pub const DEMO: bool = cfg!(feature = "demo");

#[cfg(test)]
#[path = "tests/announcements.rs"]
mod announcement_tests;
#[cfg(test)]
#[path = "tests/backup.rs"]
mod backup_tests;
#[cfg(test)]
#[path = "tests/data__course_rooms.rs"]
mod course_room_tests;
#[cfg(test)]
#[path = "tests/data.rs"]
mod data_tests;
#[cfg(all(test, moodle_ws_captures))]
#[path = "tests/lms_enrolment_capture.rs"]
mod lms_enrolment_capture;
#[cfg(all(test, moodle_ws_captures, moodle_course_id))]
#[path = "tests/lms_ingest_capture.rs"]
mod lms_ingest_capture;
#[cfg(test)]
#[path = "tests/support.rs"]
mod test_support;
