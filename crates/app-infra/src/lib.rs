//! The infrastructure under Core (slotledger `9ghrzq`, `ygjage`): tools the
//! other crates call, none of which acts by itself or knows a business rule.
//! The clock, task ownership, durable file writes, the secret vault port and
//! the HTTP base live here, because the store and the school gateway both
//! need them and cannot see each other.
//!
//! Nothing here names a school protocol, a store table or a cloud service.
//! It depends on `app-rules` only. `yarn core:layers` checks that.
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
