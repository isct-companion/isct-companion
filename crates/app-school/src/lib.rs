//! The school: signing in, the sessions, what is read from and written to its
//! sites, and the school pages shown inside the app. It never touches the
//! store and never decides when to read; it hands out what the school
//! answered and what its accounts allow. It uses the rules, infrastructure,
//! school parsers and optional campus tools.
//!
//! The modules are declared lowest first: each uses those before it, never
//! one after it.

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

pub mod hosts;

pub mod session;

pub mod moodle;

pub mod kyomu;

pub mod files;

pub mod browser;

#[cfg(feature = "campus-vpn")]
pub mod vpn;

#[cfg(feature = "campus-printer")]
pub mod printer;
