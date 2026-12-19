//! The kind of read failure (`app_rules::freshness::failure`) each network error
//! is.
use crate::net::NetError;
pub(crate) use app_rules::freshness::failure::ReadFailure;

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
