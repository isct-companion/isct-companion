//! Send bounded HTTP requests and track host health while callers choose hosts and protocols.

mod breaker;
pub mod cookies;
#[cfg(feature = "demo")]
mod demo;
#[cfg(feature = "demo")]
use demo::network_gate;
pub mod redact;
mod response;
mod tls;
mod transport;

pub use response::{
    host_failing, read_response_limited, write_body, BodyError, BodyWritten, Response,
};
pub use transport::{classify, Http};

use app_rules::error::{Coded, ErrorCode};
use app_rules::freshness::failure::ReadFailure;
use std::{future::Future, pin::Pin, time::Duration};
use url::Url;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Public hosts shared with the demo resolver.
pub const DATA_HOST: &str = "data.isctcomp.app";
#[cfg(any(feature = "demo", feature = "test-support"))]
pub const API_HOST: &str = "api.isctcomp.app";

/// Sent on every request: reqwest sends no User-Agent of its own.
pub const USER_AGENT: &str = "Mozilla/5.0 (compatible; IsctCompanion/0.1)";
/// A `reqwest` client builder with the TLS every Core and shell client uses:
/// rustls with ring and the platform verifier (reqwest 0.13's default
/// verifier). Build every client through this, never `reqwest::Client::builder`:
/// without a process crypto provider reqwest panics when the client is built.
pub fn client_builder() -> reqwest::ClientBuilder {
    tls::install_provider();
    let builder = reqwest::Client::builder();
    // The demo scene's one network gate: every Core and shell client
    // uses the same restricted DNS resolver.
    #[cfg(feature = "demo")]
    let builder = network_gate(builder);
    builder
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum NetError<H> {
    #[error("offline")]
    Offline,
    #[error("DNS lookup failed")]
    Dns,
    #[error("TLS failed: {0}")]
    Tls(String),
    #[error("connection failed: {0}")]
    Connect(String),
    #[error("no data for too long")]
    Stalled,
    #[error("deadline exceeded")]
    Deadline,
    #[error("response too large")]
    TooLarge,
    #[error("HTTP {0}")]
    Http(u16),
    #[error("{host:?} paused until {until_unix}")]
    HostPaused { host: H, until_unix: i64 },
    #[error("sign-in required")]
    SignInRequired,
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Invalid(String),
}

impl<H: std::fmt::Debug> Coded for NetError<H> {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Offline => ErrorCode::Offline,
            Self::Dns | Self::Tls(_) | Self::Connect(_) | Self::Http(_) => ErrorCode::Network,
            Self::Stalled | Self::Deadline => ErrorCode::Timeout,
            Self::TooLarge => ErrorCode::TooLarge,
            Self::HostPaused { .. } => ErrorCode::HostPaused,
            Self::SignInRequired => ErrorCode::SignInRequired,
            Self::Cancelled => ErrorCode::Cancelled,
            Self::Invalid(_) => ErrorCode::InvalidInput,
        }
    }
}

impl<H> From<&NetError<H>> for ReadFailure {
    fn from(error: &NetError<H>) -> Self {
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_bytes: usize,
    pub deadline: Duration,
}

impl Limits {
    /// One HTML page or API call.
    pub const fn page() -> Self {
        Self {
            max_bytes: 4 * 1024 * 1024,
            deadline: Duration::from_secs(60),
        }
    }

    /// A large listing, such as a whole-department catalog search.
    pub const fn bulk() -> Self {
        Self {
            max_bytes: 16 * 1024 * 1024,
            deadline: Duration::from_secs(180),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Body {
    None,
    Form(Vec<(String, String)>),
    Json(serde_json::Value),
    /// Bytes under their content type, such as a multipart upload. Sending
    /// them is bounded by the deadline alone: a large upload outlasts the
    /// stall window before the server can answer.
    #[cfg(feature = "agent")]
    Bytes {
        content_type: String,
        bytes: bytes::Bytes,
    },
}

#[derive(Clone, Debug)]
pub struct NetRequest<H> {
    pub host: H,
    pub method: reqwest::Method,
    /// Must belong to `host`; https only.
    pub url: Url,
    /// Includes Cookie, Referer and Range when the caller needs them.
    pub headers: Vec<(reqwest::header::HeaderName, String)>,
    pub body: Body,
    pub limits: Limits,
}

#[cfg(any(test, feature = "test-support"))]
impl<H> NetRequest<H> {
    /// A GET with page limits and no extra headers.
    pub fn get(host: H, url: Url) -> Self {
        Self {
            host,
            method: reqwest::Method::GET,
            url,
            headers: Vec::new(),
            body: Body::None,
            limits: Limits::page(),
        }
    }
}
