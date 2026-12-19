//! The infrastructure under Core (slotledger `9ghrzq`, `ygjage`): tools the
//! other crates call, none of which acts by itself or knows a business rule.
//! The clock, task ownership, durable file writes, the secret vault port, the
//! HTTP base and the OAuth grant live here, because the store and the school
//! gateway both need them and cannot see each other. The embedded web views
//! live here too, with their sites left to the caller.
//!
//! Callers own scheduling, what is stored where, and the services' protocols.
//! Of our crates it may depend on `app-rules` only; `yarn core:layers` checks.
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
pub mod clock;

pub mod lock;

pub mod tasks;

pub mod files;

pub mod vault;

pub mod http;

pub mod diagnostics;

pub mod oauth;

pub mod web_view;
