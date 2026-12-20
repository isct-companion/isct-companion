//! How the school's pages are read: from the HTML a page answered with to what
//! it says, and what of it is refused. Pages are fetched elsewhere, and the
//! records and addresses are `app_rules::school`'s.
//!
//! `login` and `kyomu` read this school's own sites; `lms` reads Moodle.

pub(crate) mod login;

pub(crate) mod kyomu;

pub(crate) mod lms;

use app_rules::school::{kyomu::HOST as KYOMU_HOST, lms::is_lms_origin};

/// The school's notice when `html`, the page `url` answered with, says that
/// 教務Web or the LMS is under maintenance now; `None` for any other page.
/// The one maintenance check of sign-in, verification and reads alike.
pub(crate) fn maintenance_notice(url: &url::Url, html: &str) -> Option<String> {
    if url.scheme() != "https" {
        return None;
    }
    match url.host_str()? {
        KYOMU_HOST => kyomu::maintenance_notice(html),
        _ if is_lms_origin(url) => lms::maintenance_notice(html),
        _ => None,
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub(crate) struct SchoolParseError(String);

impl From<String> for SchoolParseError {
    fn from(message: String) -> Self {
        Self(message)
    }
}

impl From<&str> for SchoolParseError {
    fn from(message: &str) -> Self {
        Self(message.to_string())
    }
}

impl From<serde_json::Error> for SchoolParseError {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}
