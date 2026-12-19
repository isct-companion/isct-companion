//! Mechanisms that know no business rule (slotledger `9ghrzq`, `ygjage`): the
//! clock, task ownership, durable file writes, the secret vault port and the
//! engine that schedules background work.
//!
//! Nothing here names a school protocol, a store table or a cloud service,
//! and the crate carries no HTTP client and no database. It depends on
//! `core-domain` only. `yarn core:layers` checks that.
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
