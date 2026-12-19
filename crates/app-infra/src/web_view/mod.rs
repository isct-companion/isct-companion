//! The web views an app embeds: the port a shell implements over its
//! platform's engine, and the record of which views and popups are open and
//! what the host last reported of each (`Views`). It does not know the sites
//! behind the views, what their pages may load, or who signs in to them;
//! those are the caller's, and so is the type `S` that names a site.

mod port;
mod rules;
mod screen;
mod stores;
mod views;

pub use port::*;
pub use rules::*;
pub use screen::Screen;
#[cfg(any(test, feature = "test-support"))]
pub use stores::test_support;
pub use stores::{
    SharedStore, StoreError, StoreQueue, Valid, WebCookie, WebCookieRead, HTTP_DATE,
    WEB_STORE_LIMIT,
};
pub use views::{PageState, View, Views, Window};
