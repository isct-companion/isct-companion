//! Local state (slotledger `9ghrzq`, `ygjage`): the SQLite store, the
//! transactions that write school and public data into it, its backups, and
//! the person's files on disk. Every record keeps its source and version.
//!
//! Callers supply the data and decide when to fetch or save it. Nothing here
//! knows a school endpoint, a page format or a sign-in, and nothing uses the
//! network; `yarn core:layers` checks that.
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

// Lowest first: a module uses only those above it.
pub mod store;

pub mod ingest;

pub mod backup;

pub mod files;

#[cfg(any(test, feature = "test-support"))]
#[path = "tests/support.rs"]
pub mod test_support;
