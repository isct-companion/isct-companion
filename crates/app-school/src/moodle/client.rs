//! The LMS client of the signed-in Science account and its requests with the
//! site session's cookies.
use super::{envelope::EnvelopeError, token::Slot, MoodleError};
use crate::{
    hosts::{Host, NetError, NetRequest, Response},
    pages::{
        lms::{page_config, PageConfig},
        maintenance_notice,
    },
    session::{auth::SchoolAuthService, Attempt, CredentialSignal},
};
use app_infra::http::{Body, Limits};
use app_rules::school::lms::{is_lms_origin, LMS_WWWROOT};
use reqwest::Method;
use std::sync::{Arc, Mutex};
use url::Url;

pub(super) fn lms_url(path: &str) -> Result<Url, MoodleError> {
    Url::parse(&format!("{LMS_WWWROOT}/{path}")).map_err(|_| MoodleError::Malformed("LMS URL"))
}

/// A redirect to a sign-in page: off the LMS origin, or Moodle's own login.
pub(super) fn sign_in_redirect(location: &str, base: &Url) -> bool {
    // Only http(s) locations are parsed; the launch's app-scheme answer is
    // handled by `token` and must never reach a generic URL parser.
    let lower = location.trim_start().to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with('/')) {
        return false;
    }
    base.join(location)
        .is_ok_and(|url| !is_lms_origin(&url) || url.path().contains("/login/"))
}

/// The signed-in dashboard: its HTML (timetable block) and `M.cfg`, and
/// the site instance it was read on.
pub(crate) struct Dashboard {
    pub(super) html: String,
    pub(super) url: Url,
    pub(super) config: PageConfig,
    pub(super) instance: u64,
}

/// Reads LMS data for the signed-in Science account.
pub struct MoodleClient {
    pub(super) auth: Arc<SchoolAuthService>,
    /// One load or launch of the token at a time (held across the launch).
    pub(super) flight: tokio::sync::Mutex<()>,
    /// The token and what is known of it, for the account generation it was
    /// got in; another generation's reads as unchecked.
    pub(super) slot: Mutex<Option<Slot>>,
    /// Told whenever what `token_fact` says changes.
    pub(super) signal: Arc<CredentialSignal>,
}

impl MoodleClient {
    pub fn new(auth: Arc<SchoolAuthService>, signal: Arc<CredentialSignal>) -> Self {
        Self {
            auth,
            flight: tokio::sync::Mutex::new(()),
            slot: Mutex::new(None),
            signal,
        }
    }

    pub(super) fn envelope_error(attempt: &Attempt, error: EnvelopeError) -> MoodleError {
        match error {
            EnvelopeError::NotJson => MoodleError::Malformed("not JSON"),
            EnvelopeError::InvalidToken => MoodleError::InvalidToken,
            EnvelopeError::ServiceUnavailable(code) => MoodleError::ServiceUnavailable(code),
            EnvelopeError::InvalidSesskey => MoodleError::InvalidSesskey,
            EnvelopeError::SignInRequired => MoodleError::SignInRequired,
            // The LMS's maintenance is the site session's state: its host
            // pauses and the session snapshot shows it.
            EnvelopeError::Maintenance => MoodleError::Net(attempt.maintenance(None)),
            EnvelopeError::Api(code) => MoodleError::Api(code),
        }
    }

    /// One request with the LMS site session's cookies. Every cookie answer
    /// passes the maintenance check here, whatever its caller expected.
    async fn cookie_send(
        attempt: &Attempt,
        method: Method,
        url: Url,
        body: Body,
    ) -> Result<Response, MoodleError> {
        let response = attempt
            .send(NetRequest {
                host: Host::Moodle.name(),
                method,
                url,
                headers: Vec::new(),
                body,
                limits: Limits::page(),
            })
            .await?;
        Self::maintenance(attempt, &response)?;
        Ok(response)
    }

    pub(super) async fn cookie_get(attempt: &Attempt, url: Url) -> Result<Response, MoodleError> {
        Self::cookie_send(attempt, Method::GET, url, Body::None).await
    }

    pub(super) async fn cookie_post(
        attempt: &Attempt,
        url: Url,
        body: Body,
    ) -> Result<Response, MoodleError> {
        Self::cookie_send(attempt, Method::POST, url, body).await
    }

    /// Moodle's maintenance page, with any status, is the site session's
    /// maintenance (`Attempt::maintenance`), never an answer of the request.
    /// A JSON answer is not that page (`sitemaintenance` in JSON is the
    /// envelope's) and is not parsed as HTML.
    pub(super) fn maintenance(attempt: &Attempt, response: &Response) -> Result<(), MoodleError> {
        if response
            .content_type()
            .is_some_and(|kind| kind.contains("json"))
        {
            return Ok(());
        }
        match response
            .text()
            .ok()
            .and_then(|html| maintenance_notice(&response.url, &html))
        {
            Some(notice) => Err(MoodleError::Net(attempt.maintenance(Some(notice)))),
            None => Ok(()),
        }
    }

    /// A page GET that must answer 200 with HTML; a redirect to sign-in is
    /// `SignInRequired`.
    pub(super) async fn cookie_page(attempt: &Attempt, url: Url) -> Result<String, MoodleError> {
        let response = Self::cookie_get(attempt, url.clone()).await?;
        match response.status {
            200 => Ok(response.text()?),
            300..=399 => Err(match response.location() {
                Some(location) if sign_in_redirect(&location, &url) => MoodleError::SignInRequired,
                _ => MoodleError::Net(NetError::Http(response.status)),
            }),
            status => Err(MoodleError::Net(NetError::Http(status))),
        }
    }

    pub(super) async fn load_dashboard(attempt: &Attempt) -> Result<Dashboard, MoodleError> {
        let url = lms_url("my/")?;
        let html = Self::cookie_page(attempt, url.clone()).await?;
        let config = page_config(&html);
        // A page without a sesskey is a sign-in form, not the dashboard.
        if config.sesskey.is_none() {
            return Err(MoodleError::SignInRequired);
        }
        let instance = attempt.instance().await?;
        Ok(Dashboard { html, url, config, instance })
    }
}
