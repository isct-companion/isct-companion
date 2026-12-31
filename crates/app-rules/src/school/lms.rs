//! The LMS's records as every layer reads them, the addresses and ids they
//! carry, and the course names and terms in them. Reading a page or an answer
//! into them is `app_school`'s.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use url::Url;

/// The LMS site root. The school has served Moodle under this fixed
/// academic-year path since the merger; `SCHOOL-LMS-YEAR-ROLLOVER` covers a
/// move.
pub const LMS_WWWROOT: &str = "https://lms.s.isct.ac.jp/2025";
/// The path every LMS page lives under.
pub const LMS_PATH: &str = "/2025/";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LmsCourse {
    pub id: u64,
    #[serde(default)]
    pub fullname: String,
    #[serde(default)]
    pub shortname: String,
    #[serde(default)]
    pub idnumber: String,
    #[serde(default, deserialize_with = "category_number")]
    pub coursecategory: u64,
    #[serde(default)]
    pub startdate: i64,
    #[serde(default)]
    pub enddate: i64,
    #[serde(default)]
    pub viewurl: String,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LmsTimetable {
    pub term: String,
    pub meetings: HashMap<u64, Vec<Value>>,
    pub unscheduled: Vec<u64>,
}

/// How far one's own work on an assignment or quiz is.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Submission {
    /// The LMS lists the work, but nothing read says what became of it.
    Unknown,
    Open,
    Submitted,
    Graded,
}

impl Submission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Open => "open",
            Self::Submitted => "submitted",
            Self::Graded => "graded",
        }
    }
}

/// What an assignment or quiz page showed about one's own work.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AssignState {
    pub submission: Submission,
    pub grade: Option<String>,
    /// Whether the page still offers to add or edit a submission. Absent for
    /// quizzes.
    pub accepts_submission: Option<bool>,
    /// Whether the assignment is handed in as files. Only its settings say
    /// so, so a state read from the page leaves it absent.
    pub takes_files: Option<bool>,
}

/// `lms.enrolment/all`: every enrolled course and the timetable grids, the
/// dashboard's current grid first.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LmsEnrolment {
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub courses: Vec<LmsCourse>,
    #[serde(default)]
    pub timetables: Vec<LmsTimetable>,
}

/// `lms.deadlines/all`: open work (action events) and the upcoming view.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LmsDeadlines {
    #[serde(default)]
    pub action_events: Vec<Value>,
    #[serde(default)]
    pub dated_events: Vec<Value>,
}

/// Forum metadata comes directly from the transport. Only the teacher's body is HTML.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ForumPost {
    pub id: String,
    pub title: String,
    pub source_url: String,
    pub posted_at: Option<String>,
    pub body_html: String,
}

/// `lms.course/{id}`: the course's whole outline. `modules` is the complete
/// inventory of its modules; one that is absent was removed.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LmsCourseContent {
    pub course_id: u64,
    #[serde(default)]
    pub sections: Vec<Value>,
    #[serde(default)]
    pub modules: Vec<Value>,
}

/// `lms.assign/{id}`: one's own state of each assignment and quiz of a
/// course, by cmid. A listed activity without a state said nothing about
/// one's work (no attempt record).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LmsAssignStates {
    pub course_id: u64,
    #[serde(default)]
    pub states: HashMap<u64, AssignState>,
}

/// `lms.history/{YYYY-MM}`: the assignment and quiz deadlines of one month's
/// calendar.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LmsHistoryMonth {
    pub month: String,
    #[serde(default)]
    pub events: Vec<Value>,
}

/// What the store holds of one module, so a course read fetches details only
/// for modules that changed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StoredModule {
    /// The content stamp of the last read (newest file time), when known.
    pub modified: Option<i64>,
    /// Whether a body is stored.
    pub has_body: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ResolvedResource {
    File { url: String },
    External { url: String },
    Folder { files: Vec<ResolvedFile> },
    Login,
    Unresolved,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ResolvedFile {
    pub name: String,
    pub url: String,
}

pub fn id_of(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn category_number<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::Number(number) => number.as_u64().unwrap_or(0),
        Value::String(text) => text.trim().parse().unwrap_or(0),
        _ => 0,
    })
}

pub fn is_lms_origin(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("lms.s.isct.ac.jp")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

/// The page of an assignment, the only LMS activity that can take files. The
/// LMS lists quizzes as dated work too, but they are answered on their page.
pub fn is_assignment_page(url: &Url) -> bool {
    is_lms_origin(url) && url.path().ends_with("/mod/assign/view.php")
}

pub fn is_plugin_file_url(url: &Url) -> bool {
    is_lms_origin(url)
        && url.path_segments().is_some_and(|segments| {
            segments
                .into_iter()
                .any(|segment| segment == "pluginfile.php")
        })
}

pub(crate) fn file_name(url: &Url) -> String {
    let segment = url.path_segments().and_then(|mut path| path.next_back());
    percent_encoding::percent_decode_str(segment.unwrap_or_default())
        .decode_utf8_lossy()
        .into_owned()
}

pub fn lms_url(raw: &str) -> bool {
    Url::parse(raw).is_ok_and(|url| is_lms_origin(&url))
}

pub fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let decoded = rest.find(';').filter(|end| *end <= 10).and_then(|end| {
            let entity = &rest[1..end];
            let character = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ => entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                    .and_then(char::from_u32)
                    .filter(|character| *character != '\0'),
            }?;
            Some((character, end))
        });
        match decoded {
            Some((character, end)) => {
                out.push(character);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn split_title(fullname: &str, language: &str) -> Value {
    if let Some((ja, en)) = fullname.split_once(" / ") {
        return json!({"ja": ja.trim(), "en": en.trim()});
    }
    if language.to_ascii_lowercase().starts_with("ja") {
        json!({"ja": fullname.trim()})
    } else {
        json!({"en": fullname.trim()})
    }
}

/// The year a course's short name ends in, as `[2026]`. Records hold a year as
/// an `i32`; a larger number is none.
pub fn year_of(shortname: &str) -> Option<u32> {
    let open = shortname.rfind('[')?;
    let year: i32 = shortname
        .get(open + 1..shortname.len().checked_sub(1)?)?
        .parse()
        .ok()?;
    year.try_into().ok()
}

/// The LMS category name is the quarter the course starts in (verified
/// 2026-10-03 for 2025 and 2026 courses); anything else is unplaced.
pub fn quarter_of(_year: Option<u32>, category: u64) -> Vec<String> {
    match category {
        1..=4 => vec![format!("{category}Q")],
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "../tests/school__lms.rs"]
mod tests;
