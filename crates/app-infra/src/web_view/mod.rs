//! The web views an app embeds: the port a shell implements over its
//! platform's engine (`Browser`) and over their cookies (`stores`), the record
//! of which views and popups are open, what the host last reported of each
//! and what is on screen (`Views`), and the rules an address or a request
//! decides by itself (`rules`). It does not know the sites behind the views or
//! who signs in to them; those are the caller's, and so is the type `S` that
//! names a site.

mod arrival;
mod last_page;
mod look;
mod port;
mod rules;
mod screen;
mod stores;
mod views;

pub use arrival::{Arrival, PageMoves};
pub use last_page::{forget_last_page, LastPage};
pub use look::{document_scripts, send_look, Look};
pub use port::*;
pub use rules::*;
pub use screen::Screen;
#[cfg(any(test, feature = "test-support"))]
pub use stores::test_support;
pub use stores::{
    SharedStore, StoreAnswer, StoreError, StoreQueue, Valid, WebCookie, WebCookieRead, HTTP_DATE,
    WEB_STORE_LIMIT,
};
pub use views::{PageState, View, Views, Window};
