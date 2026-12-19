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

pub mod about;
#[cfg(feature = "agent")]
pub mod agent;
pub mod announcements;
use app_rules::freshness::backoff;
pub mod backup;
#[cfg(feature = "campus-map")]
pub mod campus_map;
pub use app_rules::school::network as campus_network;
#[cfg(feature = "campus-printer")]
pub mod campus_printer;
pub mod catalog;
pub use app_infra::clock;
pub mod facade;
pub mod file_preview;
pub use app_rules::workspace::contracts;
pub use facade::Core;
pub mod course_files;
pub mod course_materials;
pub mod course_query;
pub mod data;
pub mod deadlines;
// The demo scene exists only in a debug build of the separate demo app; a
// release build that asks for it does not compile.
#[cfg(all(feature = "demo", not(debug_assertions)))]
compile_error!("the `demo` feature is for debug builds only");
#[cfg(feature = "demo")]
pub mod demo;
/// Whether this Core is the demo scene's. Each shell asserts at compile time
/// that it matches its own `demo` feature, so Cargo cannot switch the scene
/// on in Core alone (its clock and school gates) under a normal app's data.
pub const DEMO: bool = cfg!(feature = "demo");
pub mod diagnostics;
pub use app_rules::files::names as download_names;
pub mod error_code;
pub mod events;
pub mod exam_share;
pub mod feedback;
pub mod hand_in;
#[cfg(any(feature = "agent", feature = "desktop-workspaces"))]
pub(crate) use app_rules::text::html as html_text;
pub(crate) mod jobs;
// The jobs' old paths.
pub(crate) use jobs::public::subscriptions;
pub use jobs::{
    cloud as cloud_sync,
    cloud::credentials as cloud_credentials,
    exports as scheduler,
    public::{references as reference_refresh, updates as app_updates},
};
pub(crate) mod kyomu_ingest;
pub use app_rules::school::site as lifecycle;
pub mod lms_ingest;
pub use app_rules::text::locale;
pub use tool_matrix as matrix_scan;
pub mod net;
pub mod notes;
pub mod notification;
pub use app_infra::oauth;
#[cfg(feature = "operations")]
mod operation_schema;
#[cfg(feature = "operations")]
pub mod operations;
#[cfg(feature = "os-vault")]
pub mod os_vault;
pub mod plan;
pub mod ports;
pub mod reset;
pub(crate) use app_rules::rooms;
pub mod runtime;
pub use app_infra::tasks as runtime_tasks;
pub mod saved_secrets;
pub mod schedule;
mod school;
pub mod school_service;
// The old paths of what moved into `school`.
pub use school::browser as school_browser;
pub use school::browser::kyomu_guide;
pub use school::files::downloads;
pub use school::files::handed_over as school_files;
pub use school::session as school_session;
pub use school::session::auth as school_auth;

pub mod storage;
pub use app_rules::workspace::study_profile;
#[cfg(feature = "agent")]
pub(crate) mod submissions;
pub(crate) mod sync_state;
#[cfg(test)]
#[path = "tests/support.rs"]
pub(crate) mod test_support;
#[cfg(feature = "ts")]
pub mod ts_export;
pub mod widgets;
pub mod workspace;
pub mod workspace_changes;

#[cfg(feature = "campus-vpn")]
pub use school::vpn;
#[cfg(feature = "desktop-workspaces")]
pub mod workspaces;
