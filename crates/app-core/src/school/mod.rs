//! The school: signing in, the sessions, what is read from and written to its
//! sites, and the school pages shown inside the app. It never touches the
//! store and never decides when to read; it hands out what the school
//! answered and what its accounts allow. Outside itself it uses the pure
//! rules and the infrastructure only, so it can become a crate of its own.
//!
//! The modules are declared lowest first: each uses those before it, never
//! one after it.

pub(crate) mod hosts;

pub mod session;

pub(crate) mod moodle;

pub(crate) mod kyomu;

pub(crate) mod files;

pub mod browser;

#[cfg(feature = "campus-vpn")]
pub mod vpn;

#[cfg(feature = "campus-printer")]
pub(crate) mod printer;
