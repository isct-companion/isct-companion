//! The web views an app embeds: the port a shell implements over its
//! platform's engine. It does not know the sites behind the views, what their
//! pages may load, or who signs in to them; those are the caller's, and so is
//! the type `S` that names a site.

mod port;
pub use port::*;
