//! What a failed request says of a write or a read: whether anything reached
//! the LMS, and what it answered.
use super::TransportError;
#[cfg(feature = "agent")]
use crate::moodle::fields::text;
use crate::{
    hosts::{NetError, Response},
    moodle::{envelope::rest_result, MoodleClient, MoodleError},
    session::{AccountWait, Attempt, Blocked, RunError},
};
use serde_json::Value;

/// A read that ended without its answer.
pub(super) fn run_error(error: RunError<MoodleError>) -> TransportError {
    match error {
        RunError::Op(error) => read_error(error),
        RunError::Blocked(Blocked { wait: AccountWait::Person, .. }) => {
            TransportError::SignInRequired
        }
        RunError::Blocked(_) | RunError::Offline => {
            TransportError::NotSent("the school cannot be reached now".into())
        }
        RunError::Net(error) => TransportError::NotSent(error.to_string()),
        RunError::Cancelled => TransportError::NotSent("signed out or reset".into()),
        RunError::Deadline => TransportError::NotSent("timed out".into()),
    }
}

/// A write's HTTP answer: the error envelope first, as for reads. A gateway
/// refusal (4xx) never reached Moodle; a 5xx or an unreadable body may have.
pub(super) fn answer(attempt: &Attempt, response: &Response) -> Result<Value, TransportError> {
    // The maintenance page answered instead: the write did not run.
    MoodleClient::maintenance(attempt, response).map_err(read_error)?;
    match response.status {
        200 => rest_result(&response.body).map_err(|error| {
            match MoodleClient::envelope_error(attempt, error) {
                MoodleError::Malformed(what) => TransportError::Uncertain(what.into()),
                other => read_error(other),
            }
        }),
        status @ 400..=499 => Err(TransportError::Rejected(format!("HTTP {status}"))),
        status => Err(TransportError::Uncertain(format!("HTTP {status}"))),
    }
}

/// A failed read, or a write refused before it ran.
pub(super) fn read_error(error: MoodleError) -> TransportError {
    match error {
        MoodleError::SignInRequired | MoodleError::InvalidToken | MoodleError::InvalidSesskey => {
            TransportError::SignInRequired
        }
        MoodleError::Api(code) | MoodleError::ServiceUnavailable(code) => {
            TransportError::Rejected(code)
        }
        other => TransportError::NotSent(other.to_string()),
    }
}

/// A write whose request failed: only a failure before anything left the
/// device proves nothing reached the LMS.
pub(super) fn sent_error(error: NetError) -> TransportError {
    match error {
        NetError::Offline
        | NetError::Dns
        | NetError::Tls(_)
        | NetError::HostPaused { .. }
        | NetError::Invalid(_) => TransportError::NotSent(error.to_string()),
        other => TransportError::Uncertain(other.to_string()),
    }
}

/// The warning codes of a refused write, for logs; never their messages.
#[cfg(feature = "agent")]
pub(super) fn warning_codes(warnings: &[Value]) -> String {
    warnings
        .iter()
        .filter_map(|warning| text(warning, "warningcode"))
        .map(|code| code.chars().take(64).collect::<String>())
        .collect::<Vec<_>>()
        .join(",")
}
