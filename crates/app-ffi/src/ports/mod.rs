//! The ports a phone's shell implements for Core, one file each. Native
//! callbacks implement OS mechanisms, never domain state machines.
mod browser;
mod browser_auth;
mod cloud_storage;
mod google_drive;
mod platform;
mod vault;
mod web_cookies;

pub(crate) use browser::Browser;
pub use browser::{
    attachment_shown_in_place, school_site_name, school_start_url, BrowserAction, BrowserCommand,
    BrowserEvents, DenyReason, NativeBrowser, NavigationDecision, NavigationKind,
    NavigationRequest, NewWindowDecision, NewWindowRequest,
};
#[cfg(not(feature = "demo"))]
pub(crate) use browser_auth::BrowserAuth;
pub use browser_auth::{NativeBrowserOpener, NativeWebAuthSession};
pub(crate) use cloud_storage::{cloud_stores, NoCloud};
pub use cloud_storage::{cloudkit_record, CloudKitRecord, CloudObject, NativeCloud};
pub use google_drive::NativeDriveTokens;
pub(crate) use google_drive::{DriveAuth, DriveSignIn};
pub use platform::PlatformPorts;
pub(crate) use vault::Vault;
pub use vault::{vault_item, NativeVault, VaultItem};
pub(crate) use web_cookies::WebCookies;
#[cfg(not(feature = "volatile-web-sessions"))]
pub use web_cookies::{identity_pages, read_cookie_info};
pub use web_cookies::{is_school_domain, NativeWebCookies, WebCookie, WebCookieRead};
