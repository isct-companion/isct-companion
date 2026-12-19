//! The environment (slotledger `9ghrzq`, `ygjage`): Core's one way out to the
//! world. The clock, task ownership, durable file writes, the secret vault
//! port and the HTTP base live here, so a demo or a test swaps the world in
//! one place.
//!
//! Nothing here names a school protocol, a store table or a cloud service.
//! It depends on `app-domain` only. `yarn core:layers` checks that.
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
