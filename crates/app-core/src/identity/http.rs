//! The two anonymous services, each over a client of its own: the review
//! service must not see the identity service's connection, and the other
//! way round.
use super::IdentityError;
use app_infra::http::{client_builder, read_response_limited};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{
    sync::atomic::{AtomicI64, Ordering},
    time::Duration,
};

const LIMIT: usize = 32 * 1024 * 1024;

pub(crate) struct ServiceClient {
    http: reqwest::Client,
    host: &'static str,
    /// The label a signed request names, so that a signature for one service
    /// means nothing to the other.
    pub(crate) label: &'static str,
    /// Seconds the service's clock runs ahead of this device's, once a
    /// refusal told it.
    ahead: AtomicI64,
}

/// What a request failed with: the service's own code, or the transport.
pub(crate) enum Failure {
    Refused { code: String, detail: Value },
    Transport(IdentityError),
}

impl Failure {
    /// The service's time, where it refused a request for its time.
    fn service_time(&self) -> Option<i64> {
        match self {
            Self::Refused { code, detail } if code == "clock" => detail.get("now")?.as_i64(),
            _ => None,
        }
    }
}

/// What the person tells the developers, who find the account's row by it.
fn row_code(detail: &Value) -> String {
    let code = detail.get("code").and_then(Value::as_str);
    code.unwrap_or_default().to_owned()
}

impl From<Failure> for IdentityError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Transport(error) => error,
            Failure::Refused { code, detail } => match code.as_str() {
                "clock" => Self::Clock,
                "not-school" => Self::NotSchool,
                "google" => Self::SignIn,
                "enrolled" => Self::Enrolled,
                "replaced-before" => Self::ReplacedBefore { code: row_code(&detail) },
                "account-closed" => Self::AccountClosed { code: row_code(&detail) },
                "not-enrolled" => Self::NotEnrolled,
                "not-registered" => Self::NotRegistered,
                "closed" => Self::Closed,
                "certificate" | "registration-closed" => Self::Certificate,
                "unavailable" => Self::Unavailable,
                _ => Self::Response,
            },
        }
    }
}

impl ServiceClient {
    pub(crate) fn new(host: &'static str, label: &'static str) -> Result<Self, IdentityError> {
        Ok(Self {
            http: client_builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(45))
                // No pooled connection outlives a request, so two requests
                // minutes apart do not share one.
                .pool_max_idle_per_host(0)
                .build()
                .map_err(|_| IdentityError::Unavailable)?,
            host,
            label,
            ahead: AtomicI64::new(0),
        })
    }

    pub(crate) async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        headers: &[(&str, String)],
    ) -> Result<T, Failure> {
        let bytes = match body {
            Some(body) => {
                serde_json::to_vec(body).map_err(|_| Failure::Transport(IdentityError::Response))?
            }
            None => Vec::new(),
        };
        self.send_bytes(method, path, bytes, headers)
            .await
            .and_then(|(bytes, _)| {
                serde_json::from_slice(&bytes)
                    .map_err(|_| Failure::Transport(IdentityError::Response))
            })
    }

    /// The raw answer and its entity tag. A 304 answers empty bytes.
    pub(crate) async fn send_bytes(
        &self,
        method: Method,
        path: &str,
        body: Vec<u8>,
        headers: &[(&str, String)],
    ) -> Result<(Vec<u8>, Option<String>), Failure> {
        let mut request = self
            .http
            .request(method, format!("https://{}{path}", self.host))
            .header("content-type", "application/json");
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let response = request.body(body).send().await.map_err(|error| {
            Failure::Transport(if error.is_timeout() {
                IdentityError::Timeout
            } else {
                IdentityError::Network
            })
        })?;
        let status = response.status();
        let etag = response
            .headers()
            .get("etag")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if status == StatusCode::NOT_MODIFIED {
            return Ok((Vec::new(), etag));
        }
        let bytes = read_response_limited(response, LIMIT)
            .await
            .map_err(|_| Failure::Transport(IdentityError::Network))?;
        if status.is_success() {
            return Ok((bytes.to_vec(), etag));
        }
        let detail: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let code = detail
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if code.is_empty() {
            return Err(Failure::Transport(IdentityError::Unavailable));
        }
        Err(Failure::Refused { code, detail })
    }

    /// A request signed by `key`. Where this device's clock is wrong, the
    /// service refuses it and names its own time; it is then signed once more
    /// by that time.
    pub(crate) async fn signed<T: DeserializeOwned>(
        &self,
        key: &super::keys::SigningKey,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, Failure> {
        let bytes = match body {
            Some(body) => {
                serde_json::to_vec(body).map_err(|_| Failure::Transport(IdentityError::Response))?
            }
            None => Vec::new(),
        };
        let device = || app_infra::clock::now().timestamp();
        let sign = |at| key.sign_request(self.label, method.as_str(), path, &bytes, at);
        let headers = sign(device() + self.ahead.load(Ordering::Relaxed));
        let mut answer = self
            .send_bytes(method.clone(), path, bytes.clone(), &headers)
            .await;
        if let Some(now) = answer.as_ref().err().and_then(Failure::service_time) {
            self.ahead.store(now - device(), Ordering::Relaxed);
            let headers = sign(now);
            answer = self
                .send_bytes(method.clone(), path, bytes.clone(), &headers)
                .await;
        }
        let (answer, _) = answer?;
        serde_json::from_slice(&answer).map_err(|_| Failure::Transport(IdentityError::Response))
    }
}
