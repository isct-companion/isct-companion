//! What happens without anyone asking: the plan engine and the jobs it runs.
//! Nothing here faces the person; commands and pages belong to app-core.
//!
//! Declared lowest first: a module uses those before it, never after. The
//! blank lines keep rustfmt from sorting them.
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

pub mod engine;

pub mod school;

pub mod public;

pub mod cloud;

pub mod reminders;

pub mod exports;

pub mod cleanup;

pub mod status;

pub mod events;

pub mod sync;

pub mod runtime;

#[cfg(test)]
#[path = "tests/support.rs"]
mod support;
