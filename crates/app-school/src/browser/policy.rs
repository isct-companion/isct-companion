//! What of the rules for addresses knows the school: which of them may be
//! written to disk or opened again, whose site one is, and which pages leave
//! for the system browser. The rest is in `app_infra::web_view`.

use crate::session::address::automation_target;
use app_infra::web_view::{browsing_url, without_parameters};
use app_rules::school::kyomu::KYOMU_SEARCH_PATH;
use url::Url;

/// An automation target in the form that may be written to disk or compared
/// as a page identity: no fragment, and only bounded identifying query
/// parameters, so SSO tokens and session state never reach a restore record.
pub(crate) fn restore_record(raw: &str) -> Option<String> {
    let mut url = automation_target(raw)?;
    url.set_fragment(None);
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, value)| identifies_page(&url, key, value))
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    url.set_query(None);
    if !kept.is_empty() {
        url.query_pairs_mut().extend_pairs(kept);
    }
    Some(url.to_string())
}

/// Whether the query parameter `key` of `url` says which page it is, with a
/// `value` of the form such a page has.
fn identifies_page(url: &Url, key: &str, value: &str) -> bool {
    let host = url.host_str();
    if host == Some("kyomu0.gakumu.titech.ac.jp")
        && url.path().eq_ignore_ascii_case(KYOMU_SEARCH_PATH)
        && kyomu_search_parameter(key, value)
    {
        return true;
    }
    match key {
        "id" | "course" | "page" | "section" => {
            value.len() <= 128
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        }
        // Keep only the draft editor action on the LMS assignment route.
        "action" => {
            value == "editsubmission"
                && host == Some("lms.s.isct.ac.jp")
                && url.path().ends_with("/mod/assign/view.php")
        }
        "jwc" => value.len() == 9 && all_digits(value),
        "lang" => matches!(value, "ja" | "en"),
        "plang" => matches!(value, "jpn" | "eng"),
        _ => false,
    }
}

/// A condition of 教務Web's course search.
fn kyomu_search_parameter(key: &str, value: &str) -> bool {
    match key {
        "Quarters" | "Youbi" | "KaisiJigenS" | "KamokuCodeSeries" | "HisshuKbn" => {
            value.len() <= 128
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b',')
        }
        "Lang_kj" | "Lang_ke" => value == "True",
        "TermUnit" => {
            value.len() == 5 && all_digits(value) && (value.ends_with('1') || value.ends_with('2'))
        }
        "_search" | "ZengakuSenmonAll" | "Suisho" | "Zengaku" | "Senmon" | "SE" | "MD" => {
            matches!(value, "True" | "False")
        }
        "ShinkokuNoS" | "Name" | "KyouinName" => {
            value.chars().count() <= 200 && !value.chars().any(char::is_control)
        }
        "back" => value == "0",
        _ => false,
    }
}

fn all_digits(value: &str) -> bool {
    value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Query parameters a Reload never sends again: what makes a GET act
/// (Moodle's `sesskey` and its `confirm`) and what carries a secret (tokens,
/// tickets, SAML messages). Matched without case.
const NOT_REOPENED: &[&str] = &[
    "sesskey",
    "confirm",
    "wstoken",
    "token",
    "privatetoken",
    "passport",
    "access_token",
    "refresh_token",
    "id_token",
    "code",
    "client_secret",
    "authorization_code",
    "logintoken",
    "ticket",
    "samlrequest",
    "samlresponse",
    "relaystate",
    "password",
];

/// The address the App's Reload opens again for a page the person visited:
/// the school page as it was, its fragment and the `NOT_REOPENED`
/// parameters dropped, so the page (a forum discussion's `d`, a search's
/// filters) is the same and nothing acts or leaks. Held in memory only;
/// what reaches the disk is `restore_record`.
pub(crate) fn reopen_url(raw: &str) -> Option<Url> {
    Some(without_parameters(automation_target(raw)?, NOT_REOPENED))
}

pub fn browsing_target(
    raw: &str,
    fallback: app_rules::school::site::SchoolSite,
) -> Result<super::SchoolWebTarget, super::SchoolBrowserError> {
    let url = browsing_url(raw).ok_or_else(|| {
        super::SchoolBrowserError::InvalidInput(
            "Enter an HTTP or HTTPS URL without embedded credentials.".into(),
        )
    })?;
    Ok(super::SchoolWebTarget {
        site: app_rules::school::site::SchoolSite::for_url(&url).unwrap_or(fallback),
        url,
    })
}

/// Google's own sign-in and Gmail. A school view has no Google session, so
/// the portal's Gmail tile lands on Google's "enter your email" page there;
/// the system browser is where the person is already signed in to Google.
/// Frames stay in place (an embedded Form or Doc), only pages move out.
pub(super) fn google_account_page(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(url.host_str(), Some("accounts.google.com" | "mail.google.com"))
}

#[cfg(test)]
#[path = "../tests/school__browser__policy.rs"]
mod tests;
