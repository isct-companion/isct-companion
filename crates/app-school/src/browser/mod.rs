//! The school pages shown inside the app: what a page may load or open, when
//! Core signs its view in, and what the person sees of it. The web view
//! itself is the shell's, behind `SchoolBrowser`.

mod engine;
pub mod kyomu_guide;
mod otp_types;
pub use otp_types::*;
mod policy;
mod port;
pub mod presets;
mod submission;

pub use super::session::address::automation_target;
pub use super::session::address::browsing_url;
#[cfg(not(feature = "volatile-web-sessions"))]
pub use engine::identity_pages;
pub use engine::SchoolBrowserEngine;
pub use port::*;
pub use submission::SubmissionFile;
pub use submission::{selected_files, submission_url};
pub use {
    policy::attachment_shown_in_place, policy::browsing_target, policy::download_permitted,
    policy::DenyReason,
};
pub use {submission::DraftUpload, submission::SubmissionError, submission::SubmissionMessages};
#[cfg(feature = "desktop-workspaces")]
pub const MAX_SUBMISSION_BYTES: usize = submission::MAX_SUBMISSION_BYTES;
#[cfg(feature = "desktop-workspaces")]
pub const MAX_SUBMISSION_FILES: usize = submission::MAX_SUBMISSION_FILES;

use crate::session::auth::SchoolAuthProfile;
use app_rules::school::site::SchoolSite;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolWebTarget {
    pub site: SchoolSite,
    pub url: String,
}

/// A one-time note about the page the person is looking at, shown next to
/// the address for a while. A failed load or a sign-in problem is not one:
/// it is part of [`SchoolWebPage`] for as long as it describes the page.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SchoolWebNotice {
    /// A reload the page or the engine started itself (never the App's
    /// Reload) would have sent a form again; the page was opened with GET.
    Reopened { url: String },
}

/// What the engine tells the app.
#[derive(Clone, Debug)]
pub enum SchoolWebEvent {
    /// The page the person sees of the site on screen changed; read
    /// `SchoolBrowserEngine::page` for the current value.
    Page(SchoolWebPage),
    Notice {
        site: SchoolSite,
        notice: SchoolWebNotice,
    },
}

/// Takes the engine's events.
pub type SchoolWebEvents = std::sync::Arc<dyn Fn(SchoolWebEvent) + Send + Sync>;

/// Why a web operation (signing a view in, on an App link or on Reload at
/// the sign-in page) stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SchoolWebProblem {
    /// The school could not be reached (offline, the network, maintenance,
    /// a pause after a failure). No password was sent.
    Unreachable,
    /// The school refused the saved password: Settings updates it.
    Rejected,
    /// The sign-in could not be written into the web view's store.
    Storage,
    /// The page still asks for a sign-in: Core signed in and the page did
    /// not take it, or the school wants the person on its own page.
    StillSignIn,
}

/// What the panel over a stopped sign-in offers beside "Sign in manually".
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SchoolWebAction {
    /// The App's Reload.
    Retry,
    /// Settings, at the page's account.
    UpdatePassword,
}

/// The sign-in state of the visit in front of a site.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SchoolWebAccess {
    /// Core is signing the view in: the view is covered by its panel, and
    /// the person may sign in manually on the page instead.
    SigningIn,
    /// The last web operation of the view stopped, or ended with something
    /// to say. Its panel covers the view until the person signs in manually
    /// (`cancel_sign_in`) or the view shows another page.
    Problem {
        /// What the panel's colour and icon stand for.
        problem: SchoolWebProblem,
        /// The locale key of the panel's title.
        title: String,
        /// Nobody signs the account in before then.
        time: Option<chrono::DateTime<chrono::Utc>>,
        action: Option<SchoolWebAction>,
    },
}

/// The page the person sees of a site: the frontmost popup's when one is
/// open over the view, the view's own otherwise. Every surface that shows the
/// view renders this, and only this, for its address and controls.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolWebPage {
    pub site: SchoolSite,
    /// Grows with every change; a surface keeps the newest it has seen.
    pub revision: u64,
    /// `None` until the view has a page.
    pub url: Option<String>,
    /// Popups open over the view.
    pub popups: usize,
    /// Whether the app's Back does something: step back, or close a popup
    /// at the start of its history. When it does not, Core sends nothing.
    pub back: bool,
    pub forward: bool,
    /// The page in front did not load.
    pub notice: Option<SchoolWebFailure>,
    /// A web operation runs for the view, or what its last one left to say.
    pub access: Option<SchoolWebAccess>,
    /// The page in front is a sign-in page Core could sign in with the saved
    /// credentials and is not signing in now: the account card's one-tap
    /// sign-in (Reload) shows, whether the person signs in by hand there or
    /// the automatic one got stuck (`hhdakh`).
    pub sign_in: bool,
    /// The person signs the account in by hand in a view of its own, which
    /// stands in for all the account's sites: the surface says so, with a
    /// Cancel (`close_popup`). One an App OTP setup is for is told by `otp`.
    pub by_hand: bool,
    /// The school account the site signs in with, where "Open Settings"
    /// leads; `None` for a public site.
    pub account: Option<SchoolAuthProfile>,
    pub otp: Option<SchoolOtpEnrollment>,
    /// The site's styles (experimental), the app's own look and the person's
    /// CSS and script: whether this device applies them, or `None` when
    /// there are none, so a shell shows the switch only where it does
    /// something.
    pub styles: Option<bool>,
}

/// A load of the page in front that failed. It stays until that view or
/// popup shows a later page, Core sends it a navigation, it closes, or it
/// fails again.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolWebFailure {
    /// The address it was going to, offered for Retry and Open in browser.
    pub url: Option<String>,
    pub reason: LoadFailure,
}

/// The app screen currently presenting a resident school view.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SchoolWebSurface {
    pub site: SchoolSite,
    pub id: String,
}

/// How a surface brings a site's view on screen. Every open records the
/// surface as the site's presenter.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SchoolWebEntry {
    /// As the person left it, popups included; the restored or start page
    /// when the view has none.
    Resume,
    /// An app link: the popups over the view close and the view itself goes
    /// to the URL, unless it is there already.
    Go { url: String },
    /// Back to what the surface showed before: `Resume` when the surface was
    /// the last to present the view, `Go` when another one did meanwhile.
    Return { url: String },
    /// The site's start page as it is: Core writes no identity and starts no
    /// web operation, so the person signs in on the page by hand. The
    /// Connect form offers it for the Science Tokyo portal when the school
    /// sends its one-time password by email, to set up App OTP there.
    Unsigned,
    /// The person authorized visible App Authentication setup in Settings.
    OtpSetup { username: String },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolWebResult {
    pub site: SchoolSite,
    pub url: String,
    pub phase: &'static str,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolPageCustomization {
    /// The person's own in the place of the app's (`presets`); empty while
    /// they keep the app's or this device's switch for the site is off.
    pub css: String,
    pub javascript: String,
    /// The switch the site's pages show (`SchoolWebPage::styles`): `None`
    /// when the app has no look for the site.
    #[serde(default)]
    pub styles: Option<bool>,
}

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum SchoolBrowserError {
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Platform(String),
    #[error("{0}")]
    Storage(String),
    #[error("School web sign-out has not finished.")]
    SignOutIncomplete,
    #[error("The school browser has stopped.")]
    Stopped,
}

impl app_rules::error::Coded for SchoolBrowserError {
    fn code(&self) -> app_rules::error::ErrorCode {
        use app_rules::error::ErrorCode as C;
        match self {
            Self::InvalidInput(_) => C::InvalidInput,
            Self::Platform(_) => C::Platform,
            Self::Storage(_) => C::Storage,
            // Said where to finish it: the web page shows it, not Settings.
            Self::SignOutIncomplete => C::WebSignOutIncomplete,
            Self::Stopped => C::Stopped,
        }
    }
}

impl From<BrowserError> for SchoolBrowserError {
    fn from(error: BrowserError) -> Self {
        match error {
            BrowserError::Stopped => Self::Stopped,
            BrowserError::Unavailable(message) | BrowserError::Dispatch(message) => {
                Self::Platform(message)
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/school__browser.rs"]
mod tests;
