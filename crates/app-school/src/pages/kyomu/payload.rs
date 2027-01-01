//! The trust boundary of a 教務Web read: source identity, completeness and
//! limits of what a page gave.
use super::student_pages::{Outcome, PageRead, StudentPage};
use crate::pages::SchoolParseError;
use app_rules::school::kyomu::{expected_kind, KyomuPayload, HOST};
use serde::Serialize;
use serde_json::{json, Value};
use url::Url;

const MAX_PAYLOAD_BYTES: usize = 8 * 1024 * 1024;
const MAX_RECORDS: usize = 5_000;

/// A page read in full, as `KyomuPayload::data` holds it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Complete<'a> {
    complete: bool,
    shape: &'static str,
    /// The page says in words that it lists nothing.
    empty: bool,
    #[serde(flatten)]
    page: &'a StudentPage,
}

/// Validates what [`extract_page`](super::extract_page) read: a payload with
/// status `ok`, or `unavailable` for a page the school does not offer this
/// account.
///
/// The reader only reads the fetched HTML. Trust starts here: source
/// identity, completeness, and collection limits are checked before
/// persistence sees it.
pub(crate) fn accept_page(read: PageRead) -> Result<KyomuPayload, SchoolParseError> {
    let url = Url::parse(&read.source_url).map_err(|_| "kyomu source URL is invalid")?;
    if url.scheme() != "https"
        || url.host_str() != Some(HOST)
        || expected_kind(url.path()) != Some(read.kind.as_str())
    {
        return Err("kyomu source page is not approved".into());
    }

    let (status, data, message) = match read.outcome {
        Outcome::Read(page) => ("ok", complete_data(&page)?, String::new()),
        Outcome::Unavailable(message) => ("unavailable", json!({}), message),
        // The extractor names the selector that rejected the page. Keep it: a
        // generic text alone cannot tell a changed layout from a closed window.
        Outcome::Incomplete(reason) => {
            return Err(format!("kyomu extraction was incomplete: {reason}").into());
        }
    };
    let payload = KyomuPayload {
        status: status.into(),
        source_url: read.source_url,
        kind: read.kind,
        data,
        message,
    };
    if serde_json::to_string(&payload)?.len() > MAX_PAYLOAD_BYTES {
        return Err("kyomu payload exceeds the size limit".into());
    }
    Ok(payload)
}

fn complete_data(page: &StudentPage) -> Result<Value, SchoolParseError> {
    if let StudentPage::Profile(profile) = page {
        profile.check()?;
    }
    let (count, empty) = (page.records(), page.is_empty());
    if count == 0 && !empty {
        return Err("kyomu empty result is not explicit".into());
    }
    if count > MAX_RECORDS {
        return Err("kyomu payload exceeds the record limit".into());
    }

    Ok(serde_json::to_value(Complete {
        complete: true,
        shape: page.shape(),
        empty,
        page,
    })?)
}

impl StudentPage {
    /// The name the stored read carries of how the page was laid out.
    fn shape(&self) -> &'static str {
        match self {
            Self::Profile(_) => "academic-profile",
            Self::Registrations(_) => "registration-page",
            Self::Declared { .. } => "declared-course-tables",
            Self::Grades(grades) => grades.shape(),
            Self::Requirements { .. } => "requirements-tables",
            Self::Gpa(_) => "gpa-summary",
        }
    }

    /// Whether the page lists nothing, which its reader accepts only when the
    /// page says so.
    fn is_empty(&self) -> bool {
        match self {
            Self::Profile(_) => false,
            Self::Registrations(page) => page.courses.is_empty(),
            Self::Declared { courses } => courses.is_empty(),
            Self::Grades(grades) => grades.count() == 0,
            Self::Requirements { tables } => tables.is_empty(),
            Self::Gpa(gpa) => gpa.overall.is_empty(),
        }
    }

    fn records(&self) -> usize {
        match self {
            Self::Profile(_) => 1,
            Self::Registrations(page) => page.courses.len(),
            Self::Declared { courses } => courses.len(),
            Self::Grades(grades) => grades.count(),
            Self::Requirements { tables } => tables.iter().map(|table| table.rows.len()).sum(),
            Self::Gpa(gpa) => gpa.overall.len() + gpa.terms.len() + gpa.categories.len(),
        }
    }
}
