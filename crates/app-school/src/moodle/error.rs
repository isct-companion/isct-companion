//! Why an LMS read failed, and what that means for reading it another way.
use super::MoodleFunction;
use crate::{hosts::NetError, pages::SchoolParseError, session::OpError};
use app_rules::freshness::failure::ReadFailure;
use serde_json::Value;

/// Why one Moodle read failed. Carries error codes only, never response
/// text, URLs or credentials.
#[derive(Clone, Debug)]
pub enum MoodleError {
    Net(NetError),
    SignInRequired,
    /// The token was refused even after one relaunch.
    InvalidToken,
    /// The token path is not offered (launch refused, service or function
    /// unavailable); the cookie transport takes over.
    ServiceUnavailable(String),
    InvalidSesskey,
    Api(String),
    Malformed(&'static str),
    /// The answer reported warnings about something other than an
    /// inaccessible course, so it may be incomplete.
    Partial,
}

impl From<NetError> for MoodleError {
    fn from(error: NetError) -> Self {
        match error {
            NetError::SignInRequired => Self::SignInRequired,
            other => Self::Net(other),
        }
    }
}

impl std::fmt::Display for MoodleError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Net(error) => write!(formatter, "{error}"),
            Self::SignInRequired => formatter.write_str("sign-in required"),
            Self::InvalidToken => formatter.write_str("token refused"),
            Self::ServiceUnavailable(code) => write!(formatter, "service unavailable: {code}"),
            Self::InvalidSesskey => formatter.write_str("sesskey refused"),
            Self::Api(code) => write!(formatter, "moodle error: {code}"),
            Self::Malformed(what) => write!(formatter, "unexpected response: {what}"),
            Self::Partial => formatter.write_str("answer reported warnings"),
        }
    }
}

impl MoodleError {
    /// The token path cannot serve this pull; read it with the cookie.
    pub(super) fn wants_cookie_fallback(&self) -> bool {
        matches!(
            self,
            Self::InvalidToken | Self::ServiceUnavailable(_) | Self::Api(_) | Self::Malformed(_)
        ) || matches!(
            // A gateway or a disabled web service answering the REST path;
            // a busy host is retried, not read another way.
            self,
            Self::Net(NetError::Http(status @ 400..=499)) if !app_infra::http::host_failing(*status)
        )
    }
}

/// Why one LMS key could not be read in full: the part that failed (a REST
/// function name, a page path or `validate`) and a short code. Never
/// response text, URLs or credentials.
#[derive(Clone, Debug)]
pub struct KeyError {
    pub(crate) part: &'static str,
    error: MoodleError,
    /// Failed on the session cookie (dashboard, timetable): reading it again
    /// over the cookie transport cannot help.
    cookie_side: bool,
}

/// A list a response must hold for its read to say what is no longer there
/// (`d/sgfx8a`): a missing or mistyped field is a malformed answer, never an
/// empty list. A complete empty list is `Ok(&[])`.
pub(crate) fn required_list<'v>(
    value: &'v Value,
    field: &'static str,
    function: MoodleFunction,
) -> Result<&'v [Value], KeyError> {
    value
        .get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| KeyError::new(function.name(), MoodleError::Malformed(field)))
}

impl KeyError {
    pub fn new(part: &'static str, error: MoodleError) -> Self {
        Self { part, error, cookie_side: false }
    }

    /// For `map_err`: the error of the request `part`.
    pub(crate) fn at(part: &'static str) -> impl Fn(MoodleError) -> Self {
        move |error| Self::new(part, error)
    }

    /// A rejected read: the parser's reason is logged, not carried.
    pub(super) fn parse(error: SchoolParseError) -> Self {
        log::warn!(target: "app_school::moodle", "LMS key rejected: {error}");
        Self::new("validate", MoodleError::Malformed("rejected by validation"))
    }

    /// Marks an error of a cookie request, which the cookie fallback cannot
    /// cure.
    pub(super) fn on_cookie(mut self) -> Self {
        self.cookie_side = true;
        self
    }

    pub(super) fn wants_cookie_fallback(&self) -> bool {
        !self.cookie_side && self.error.wants_cookie_fallback()
    }

    pub(crate) fn is_sign_in(&self) -> bool {
        self.error.signed_out()
    }

    pub fn is_cancelled(&self) -> bool {
        matches!(self.error, MoodleError::Net(NetError::Cancelled))
    }

    /// When the host's breaker lets requests through again, if it paused.
    pub fn paused_until(&self) -> Option<i64> {
        match self.error {
            MoodleError::Net(NetError::HostPaused { until_unix, .. }) => Some(until_unix),
            _ => None,
        }
    }

    /// The kind kept for `sync_runs.error_kind`.
    pub fn kind(&self) -> ReadFailure {
        match &self.error {
            MoodleError::Net(error) => error.into(),
            MoodleError::SignInRequired => ReadFailure::SignIn,
            MoodleError::InvalidSesskey => ReadFailure::Sesskey,
            MoodleError::InvalidToken => ReadFailure::Token,
            MoodleError::ServiceUnavailable(_) => ReadFailure::Unavailable,
            MoodleError::Api(code) => ReadFailure::Moodle(
                code.chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .take(40)
                    .collect(),
            ),
            MoodleError::Malformed(_) => ReadFailure::Parse,
            MoodleError::Partial => ReadFailure::Partial,
        }
    }
}

impl OpError for MoodleError {
    fn signed_out(&self) -> bool {
        matches!(self, Self::SignInRequired | Self::Net(NetError::SignInRequired))
    }
}

impl OpError for KeyError {
    fn signed_out(&self) -> bool {
        self.is_sign_in()
    }
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.part, self.error)
    }
}
