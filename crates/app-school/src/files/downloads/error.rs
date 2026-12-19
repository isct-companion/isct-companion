//! How a download fails, and what each failure underneath it means for one.

use crate::{
    hosts::NetError,
    session::{AccountWait, Blocked, OpError, RunError},
};
use app_infra::{http::BodyError, tasks::RuntimeTaskError};

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum FetchError {
    #[error("LMS sign-in required")]
    Login,
    #[error("LMS resource left the allowlist")]
    Invalid,
    #[error("LMS resource request failed")]
    Network,
    #[error("LMS resource request timed out")]
    Timeout,
    #[error("LMS resource request was cancelled")]
    Cancelled,
    #[error("{}", app_rules::files::COURSE_FOLDER_DENIED)]
    WriteDenied,
}

impl app_rules::error::Coded for FetchError {
    fn code(&self) -> app_rules::error::ErrorCode {
        use app_rules::error::ErrorCode as C;
        match self {
            Self::Login => C::SignInRequired,
            Self::Invalid => C::InvalidInput,
            Self::Network => C::Network,
            Self::Timeout => C::Timeout,
            Self::Cancelled => C::Cancelled,
            Self::WriteDenied => C::WriteDenied,
        }
    }
}

impl OpError for FetchError {
    fn signed_out(&self) -> bool {
        *self == FetchError::Login
    }
}

/// A download that ended without its file.
pub(super) fn run_error(error: RunError<FetchError>) -> FetchError {
    match error {
        RunError::Op(error) => error,
        RunError::Blocked(Blocked {
            wait: AccountWait::Person,
            ..
        }) => FetchError::Login,
        RunError::Blocked(_) | RunError::Offline => FetchError::Network,
        RunError::Net(error) => session_error(error),
        RunError::Cancelled => FetchError::Cancelled,
        RunError::Deadline => FetchError::Timeout,
    }
}

/// What a failed session step means for a download. Failures that are not
/// the session's stay network errors, so they never ask for a sign-in.
pub(super) fn session_error(error: NetError) -> FetchError {
    match error {
        NetError::SignInRequired => FetchError::Login,
        NetError::Invalid(_) => FetchError::Invalid,
        NetError::Stalled | NetError::Deadline => FetchError::Timeout,
        NetError::Cancelled => FetchError::Cancelled,
        _ => FetchError::Network,
    }
}

/// The course folder refused the file; any other local failure stays a
/// failed request the user can retry.
pub(super) fn write_error(error: std::io::Error) -> FetchError {
    if error.kind() == std::io::ErrorKind::PermissionDenied {
        FetchError::WriteDenied
    } else {
        FetchError::Network
    }
}

/// What a body that did not arrive whole means for a download.
pub(super) fn body_error(error: BodyError) -> FetchError {
    match error {
        BodyError::Stopped => FetchError::Cancelled,
        BodyError::Read => FetchError::Network,
        BodyError::Write(error) => write_error(error),
    }
}

/// What a wait or a run of the downloader's tasks that failed means for a
/// download: a panic is a failed request the user can retry, anything else
/// the downloader closing.
pub(super) fn task_error(error: RuntimeTaskError) -> FetchError {
    match error {
        RuntimeTaskError::Panicked => FetchError::Network,
        RuntimeTaskError::Stopped
        | RuntimeTaskError::Unavailable
        | RuntimeTaskError::Interrupted => FetchError::Cancelled,
    }
}
