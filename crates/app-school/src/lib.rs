//! The school: signing in, the sessions, what is read from and written to its
//! sites, and the school pages shown inside the app. It never touches the
//! store and never decides when to read; it hands out what the school
//! answered and what its accounts allow. It uses the rules, infrastructure
//! and optional campus tools.
//!
//! `moodle` and `pages::lms` read Moodle, with this school's one addition, the
//! dashboard's timetable block. The other `pages`, `kyomu` and the sign-ins in
//! `session` are this school's own.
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

mod pages;

pub mod session;

pub mod moodle;

pub mod kyomu;

pub mod files;

pub mod browser;

#[cfg(feature = "campus-vpn")]
pub mod vpn;

#[cfg(feature = "campus-wifi")]
pub mod wifi;

#[cfg(feature = "campus-printer")]
pub mod printer;

#[cfg(feature = "test-support")]
pub mod test_support;

#[cfg(test)]
#[path = "tests/support.rs"]
mod support;
