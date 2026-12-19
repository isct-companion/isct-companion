//! How the school names an offering: its id, its syllabus link and the code
//! the LMS prints. What an offering holds is Isct-Data's catalog.
#[cfg(not(feature = "demo"))]
use adpt_isct::urls::SYLLABUS_ORIGIN;
use unicode_normalization::UnicodeNormalization;

/// The offering a シラバス link names, by its `jwc` query value or its last
/// path segment. Offering IDs contain nine digits.
#[cfg(not(feature = "demo"))]
pub(crate) fn syllabus_offering(url: &str) -> Option<String> {
    let url = url::Url::parse(url)
        .ok()
        .filter(|url| url.origin().ascii_serialization() == SYLLABUS_ORIGIN)?;
    url.query_pairs()
        .find(|(key, _)| key == "jwc")
        .map(|(_, value)| value.into_owned())
        .or_else(|| url.path_segments()?.next_back().map(str::to_string))
        .filter(|id| valid_offering(id))
}

/// Offering ids are nine digits, the first four the academic year.
pub(crate) fn valid_offering(id: &str) -> bool {
    id.len() == 9 && id.bytes().all(|byte| byte.is_ascii_digit())
}

pub(crate) fn normalized(value: &str) -> String {
    value.nfkc().flat_map(char::to_lowercase).collect()
}

pub(crate) fn course_code_key(code: &str) -> String {
    code.nfkc().collect::<String>().trim().to_uppercase()
}

/// Remove the LMS academic-year suffix while retaining the class section.
pub fn lms_course_code(shortname: &str) -> String {
    let shortname = shortname.trim();
    shortname
        .strip_suffix(']')
        .and_then(|s| s.rsplit_once('[').map(|(head, _)| head.trim()))
        .unwrap_or(shortname)
        .to_ascii_uppercase()
}

pub use adpt_isct::urls::syllabus_url;
