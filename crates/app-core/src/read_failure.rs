//! Why a background read failed: the short kind kept in
//! `dataset_state.last_error` and `sync_runs.error_kind`. The stored names
//! (`timeout`, `http-503`, `moodle-...`) are the `Display` form; never
//! response text.
use std::fmt;

use crate::net::NetError;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum ReadFailure {
    Offline,
    Timeout,
    /// Isct-Data could not be reached; its reader keeps no finer cause.
    Network,
    Dns,
    Tls,
    Connect,
    Stalled,
    TooLarge,
    Http(u16),
    HostPaused,
    SignIn,
    Cancelled,
    /// The answer was not what the reader expects.
    Parse,
    Storage,
    Stopped,
    Superseded,
    NotEnrolled,
    /// No reader takes this key.
    Unsupported,
    InvalidKey,
    /// Moodle refused the page's session key.
    Sesskey,
    /// Moodle refused the token even after one relaunch.
    Token,
    /// Moodle does not offer the token path.
    Unavailable,
    /// Moodle's answer carried warnings, so it may be incomplete.
    Partial,
    /// Moodle's own error code.
    Moodle(String),
    /// A stored name this build does not write.
    Unknown,
}

/// Every kind whose name is fixed; `Http` and `Moodle` carry a value.
const NAMED: [(ReadFailure, &str); 23] = [
    (ReadFailure::Offline, "offline"),
    (ReadFailure::Timeout, "timeout"),
    (ReadFailure::Network, "network"),
    (ReadFailure::Dns, "dns"),
    (ReadFailure::Tls, "tls"),
    (ReadFailure::Connect, "connect"),
    (ReadFailure::Stalled, "stalled"),
    (ReadFailure::TooLarge, "too-large"),
    (ReadFailure::HostPaused, "host-paused"),
    (ReadFailure::SignIn, "sign-in"),
    (ReadFailure::Cancelled, "cancelled"),
    (ReadFailure::Parse, "parse"),
    (ReadFailure::Storage, "storage"),
    (ReadFailure::Stopped, "stopped"),
    (ReadFailure::Superseded, "superseded"),
    (ReadFailure::NotEnrolled, "not-enrolled"),
    (ReadFailure::Unsupported, "unsupported"),
    (ReadFailure::InvalidKey, "invalid-key"),
    (ReadFailure::Sesskey, "sesskey"),
    (ReadFailure::Token, "token"),
    (ReadFailure::Unavailable, "unavailable"),
    (ReadFailure::Partial, "partial"),
    (ReadFailure::Unknown, "failed"),
];

impl ReadFailure {
    /// The kind a stored name stands for.
    pub(crate) fn from_stored(name: &str) -> Self {
        if let Some(status) = name.strip_prefix("http-").and_then(|it| it.parse().ok()) {
            return Self::Http(status);
        }
        if let Some(code) = name.strip_prefix("moodle-") {
            return Self::Moodle(code.to_owned());
        }
        NAMED
            .into_iter()
            .find(|(_, known)| *known == name)
            .map_or(Self::Unknown, |(kind, _)| kind)
    }
}

impl fmt::Display for ReadFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(status) => write!(f, "http-{status}"),
            Self::Moodle(code) => write!(f, "moodle-{code}"),
            named => f.write_str(
                NAMED
                    .iter()
                    .find(|(kind, _)| kind == named)
                    .map_or("failed", |(_, name)| name),
            ),
        }
    }
}

impl From<&NetError> for ReadFailure {
    fn from(error: &NetError) -> Self {
        match error {
            NetError::Offline => Self::Offline,
            NetError::Dns => Self::Dns,
            NetError::Tls(_) => Self::Tls,
            NetError::Connect(_) => Self::Connect,
            NetError::Stalled => Self::Stalled,
            NetError::Deadline => Self::Timeout,
            NetError::TooLarge => Self::TooLarge,
            NetError::Http(status) => Self::Http(*status),
            NetError::HostPaused { .. } => Self::HostPaused,
            NetError::SignInRequired => Self::SignIn,
            NetError::Cancelled => Self::Cancelled,
            NetError::Invalid(_) => Self::Parse,
        }
    }
}
