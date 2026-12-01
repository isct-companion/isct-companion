//! Shared domain rules and state, independent of UI and platform frameworks.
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

#[cfg(feature = "agent")]
pub mod agent;
pub mod announcements;
pub mod app_updates;
pub mod backup;
#[cfg(feature = "campus-map")]
pub mod campus_map;
pub mod campus_network;
#[cfg(feature = "campus-printer")]
pub mod campus_printer;
pub mod catalog;
pub mod clock;
pub mod cloud_credentials;
pub mod facade;
pub mod file_preview;
pub use facade::Core;
pub mod cloud_sync;
pub mod contracts;
pub mod course_materials;
pub mod course_query;
pub mod data;
pub mod deadlines;
// The demo scene exists only in a debug build of the separate demo app; a
// release build that asks for it does not compile.
#[cfg(all(feature = "demo", not(debug_assertions)))]
compile_error!("the `demo` feature is for debug builds only");

#[cfg(all(feature = "dev-web-diagnostics", not(debug_assertions)))]
compile_error!("the `dev-web-diagnostics` feature is for debug builds only");
/// Lets the desktop host verify its matching compile-time feature.
pub const DEV_WEB_DIAGNOSTICS: bool = cfg!(feature = "dev-web-diagnostics");
#[cfg(feature = "demo")]
pub mod demo;
/// Whether this Core is the demo scene's. Each shell asserts at compile time
/// that it matches its own `demo` feature, so Cargo cannot switch the scene
/// on in Core alone (its clock and school gates) under a normal app's data.
pub const DEMO: bool = cfg!(feature = "demo");
pub mod diagnostics;
pub mod download_names;
pub mod downloads;
pub mod error_code;
pub mod events;
pub mod exam_share;
pub mod feedback;
#[cfg(feature = "desktop-workspaces")]
pub(crate) mod html_text;
pub mod kyomu_guide;
pub(crate) mod kyomu_ingest;
pub mod lifecycle;
pub mod lms_ingest;
pub mod locale;
pub mod matrix_scan;
pub mod net;
pub mod notes;
pub mod notification;
pub mod oauth;
pub mod plan;
pub mod ports;
pub mod reference_refresh;
pub mod reset;
pub mod runtime;
pub mod runtime_tasks;
pub mod schedule;
pub mod scheduler;
pub mod school_auth;
pub mod school_browser;
pub mod school_files;
pub mod school_service;
pub mod school_session;
mod secret_parts;
pub mod storage;
pub mod study_profile;
#[cfg(feature = "agent")]
pub(crate) mod submissions;
pub(crate) mod subscriptions;
pub(crate) mod sync_gc;
pub(crate) mod sync_state;
pub mod widgets;
pub mod workspace;
pub mod workspace_changes;

#[cfg(feature = "campus-vpn")]
pub mod vpn;
#[cfg(feature = "desktop-workspaces")]
pub mod workspaces;
