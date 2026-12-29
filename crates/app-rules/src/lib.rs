//! The pure rules of IsctCompanion (slotledger `9ghrzq`, `ygjage`).
//!
//! Everything here is a function of its arguments: no file, network, database,
//! thread or task, and no clock — the time arrives as a parameter. The crate
//! depends on none of ours.
//! `yarn core:layers` checks both.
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
pub mod text;

pub mod error;

pub mod layered;

pub mod files;

pub mod school;

pub mod rooms;

pub mod workspace;

pub mod freshness;

#[cfg(feature = "campus-map")]
pub mod campus_map;

pub mod announcements;

pub mod schedule;

pub mod merge;

pub mod views;

pub mod reviews;

pub mod finder;

#[cfg(any(test, feature = "test-support"))]
#[path = "tests/support.rs"]
pub mod test_support;
