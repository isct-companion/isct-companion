//! What a shell shares with the process Core runs in, so that it brings no
//! second one: the clock, the process log, tasks, the HTTP client's TLS and a
//! durable file write.

/// Core's clock, which a demo build fixes.
pub mod clock {
    pub use app_infra::clock::{now, offset, until};
}

/// The process log, which a person can attach to a report.
pub mod diagnostics {
    pub use app_infra::diagnostics::{
        export_text, info, initialize, log_changes, report, snapshot, DiagnosticsError, LogSnapshot,
    };
}

pub use app_infra::files::{durable_replace, failure_text};
pub use app_infra::http::client_builder;
pub use app_infra::tasks::{RuntimeTaskError, RuntimeTasks};
pub use app_jobs::runtime::{CoreRuntime, RuntimeError};
