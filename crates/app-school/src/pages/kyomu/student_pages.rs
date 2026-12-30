//! Reader for the six approved 教務Web pages, fetched by `crate::kyomu`.
//!
//! What it reads becomes the same `KyomuPayload` the former injected reader
//! produced, so persistence (`apply_kyomu_payload`) and the rows it stored are
//! unchanged. Structural checks reject a page whose shape is unfamiliar: a
//! missing table, an unknown header or an empty list without the page's own
//! "no data" text is an incomplete read, never an empty one.

use super::{
    declared::{read_declared, DeclaredCourse},
    gpa::{read_gpa, GpaSummary},
    grades::{read_grades, Grades},
    html::{clean_text, select},
    profile::{read_profile, Profile},
    registrations::{read_registrations, Registrations},
    requirements::{read_requirements, RequirementTable},
};
use app_rules::school::kyomu::{expected_kind, HOST};
use scraper::Html;
use serde::Serialize;

/// Why a page is no complete read, naming what of it was unfamiliar.
pub(super) type Incomplete = &'static str;

/// What a student page says, each in the shape its rows are stored in.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum StudentPage {
    Profile(Profile),
    Registrations(Registrations),
    Declared { courses: Vec<DeclaredCourse> },
    Grades(Grades),
    Requirements { tables: Vec<RequirementTable> },
    Gpa(GpaSummary),
}

/// One page as it was read: from which address, as which of the pages, and
/// what it gave.
#[derive(Clone, Debug)]
pub(crate) struct PageRead {
    pub(crate) source_url: String,
    pub(crate) kind: String,
    pub(crate) outcome: Outcome,
}

#[derive(Clone, Debug)]
pub(crate) enum Outcome {
    Read(StudentPage),
    /// The page says in words that it is not offered to this account.
    Unavailable(String),
    Incomplete(Incomplete),
}

/// Reads one fetched page; `source_url` is the URL that was requested. The
/// caller has already turned maintenance and sign-in answers into errors.
pub(crate) fn extract_page(source_url: &str, html: &str) -> PageRead {
    let approved = url::Url::parse(source_url)
        .ok()
        .filter(|url| url.scheme() == "https" && url.host_str() == Some(HOST));
    let kind = approved.as_ref().and_then(|url| expected_kind(url.path()));
    let outcome = match (&approved, kind) {
        (Some(url), Some(kind)) => read(kind, url, &Html::parse_document(html)),
        _ => Outcome::Incomplete("The source page is not approved."),
    };
    PageRead {
        source_url: source_url.into(),
        kind: kind.unwrap_or("unknown").into(),
        outcome,
    }
}

fn read(kind: &str, url: &url::Url, document: &Html) -> Outcome {
    if let Some(message) = unavailable(document) {
        return Outcome::Unavailable(message);
    }
    let page = match kind {
        "profile" => read_profile(document).map(StudentPage::Profile),
        "registrations" => read_registrations(document, url).map(StudentPage::Registrations),
        "declared" => read_declared(document, url).map(|courses| StudentPage::Declared { courses }),
        "grades" => read_grades(document).map(StudentPage::Grades),
        "requirements" => {
            read_requirements(document).map(|tables| StudentPage::Requirements { tables })
        }
        _ => read_gpa(document).map(StudentPage::Gpa),
    };
    page.map_or_else(Outcome::Incomplete, Outcome::Read)
}

/// Only an explicit message in the page's error region proves that a page
/// is not offered to this account. A missing table or unfamiliar DOM is an
/// error.
fn unavailable(document: &Html) -> Option<String> {
    let refusal = regex!(r"(?:このページ|本機能|当機能).*(?:利用できません|対象外)")?;
    select(
        document.root_element(),
        "#ctl00_ContentPlaceHolder1_lblError, .errorMessage, .validation-summary-errors, [role=alert]",
    )
    .into_iter()
    .map(clean_text)
    .find(|message| refusal.is_match(message))
}
