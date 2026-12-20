//! The requests of a download: which addresses one may reach, the session's
//! cookies on every hop of it, and what the school's answer means.

use super::{
    error::{body_error, session_error},
    FetchError, Fetched,
};
use crate::pages::lms::parse_resource_page;
use crate::session::{
    address::{automation_target, is_login_url, school_file_url},
    auth::SchoolAuthProfile,
    Attempt,
};
use app_infra::{
    http::{write_body, BodyError, BodyWritten, USER_AGENT},
    tasks::RuntimeTasks,
};
use app_rules::school::lms::{is_lms_origin, is_plugin_file_url, ResolvedResource};
use reqwest::header::{
    CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, COOKIE, LOCATION, RANGE,
    REFERER, SET_COOKIE,
};
use std::{collections::HashMap, future::Future, pin::Pin, sync::Mutex, time::Duration};
use tokio::fs::File;
use url::Url;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESOURCE_PAGE: u64 = 1_000_000;

pub(super) type FetchFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, FetchError>> + Send + 'a>>;

/// The cookies of a file request: a site session's attempt, or none for a
/// file on a public school page.
pub(super) type Session = Option<Attempt>;

/// What the school answered for a file Core streamed into the staging file.
#[derive(Clone, Debug, Default)]
pub(super) struct SchoolResponse {
    pub(super) url: Option<Url>,
    pub(super) disposition: Option<Vec<u8>>,
    pub(super) content_type: Option<String>,
}

pub(super) trait DownloadTransport: Send + Sync {
    fn probe<'a>(
        &'a self,
        session: Session,
        url: &'a Url,
        tasks: RuntimeTasks,
    ) -> FetchFuture<'a, u64>;

    /// Streams the LMS file at `url` into `file`. The downloader makes what
    /// was written durable before the file lands (`partial::finish`).
    fn download<'a>(
        &'a self,
        session: Session,
        url: &'a Url,
        file: &'a mut File,
        limit: Option<u64>,
        tasks: RuntimeTasks,
    ) -> FetchFuture<'a, Fetched>;

    fn resolve<'a>(
        &'a self,
        session: Session,
        url: &'a Url,
        cmid: u64,
        module: &'a str,
        tasks: RuntimeTasks,
    ) -> FetchFuture<'a, ResolvedResource>;

    /// Streams the school file at `url` into `file`, whatever its size. The
    /// downloader makes what was written durable (`partial::finish`).
    fn school_file<'a>(
        &'a self,
        session: Session,
        url: &'a Url,
        referer: Option<&'a Url>,
        file: &'a mut File,
        tasks: RuntimeTasks,
    ) -> FetchFuture<'a, SchoolResponse>;
}

/// One client per host, using the same platform TLS verification as Core requests.
#[derive(Default)]
pub(super) struct HttpTransport {
    pub(super) clients: Mutex<HashMap<String, reqwest::Client>>,
}

impl HttpTransport {
    pub(super) fn client(&self, url: &Url) -> Result<reqwest::Client, FetchError> {
        let host = url.host_str().ok_or(FetchError::Invalid)?;
        let mut clients = self.clients.lock().map_err(|_| FetchError::Network)?;
        if let Some(client) = clients.get(host) {
            return Ok(client.clone());
        }
        let client = app_infra::http::client_builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(USER_AGENT)
            .build()
            .map_err(|_| FetchError::Network)?;
        clients.insert(host.to_owned(), client.clone());
        Ok(client)
    }

    async fn request(
        &self,
        session: &Session,
        url: &Url,
        scope: Scope,
        referer: Option<&Url>,
        range: Option<&str>,
        tasks: &RuntimeTasks,
    ) -> Result<reqwest::Response, FetchError> {
        if !scope.admits(url) {
            return Err(FetchError::Invalid);
        }
        let mut current = url.clone();
        for _ in 0..=5 {
            // A public school page needs no session.
            let cookie = match session.as_ref() {
                Some(session) => session
                    .cookie_header(&current)
                    .await
                    .map_err(session_error)?,
                None => None,
            }
            .unwrap_or_default();
            if cookie.trim().is_empty() && scope == Scope::Lms {
                return Err(FetchError::Login);
            }
            let mut request = self.client(&current)?.get(current.as_str());
            if !cookie.trim().is_empty() {
                request = request.header(COOKIE, cookie);
            }
            // Only to the linking page's own origin, as a browser's default
            // policy sends a full Referer; the page URL may carry state.
            if let Some(referer) = referer.filter(|referer| referer.origin() == current.origin()) {
                request = request.header(REFERER, referer.as_str());
            }
            if let Some(range) = range {
                request = request.header(RANGE, range);
            }
            let response = tokio::select! {
                _ = tasks.closed() => return Err(FetchError::Cancelled),
                response = tokio::time::timeout(REQUEST_TIMEOUT, request.send()) => {
                    response.map_err(|_| FetchError::Timeout)?
                        .map_err(|_| FetchError::Network)
                }
            }?;
            // Redirects can rotate the session too. Keep every hop's cookies
            // and read its destination's; never forward the old header.
            let set_cookie: Vec<String> = response
                .headers()
                .get_all(SET_COOKIE)
                .iter()
                .filter_map(|value| value.to_str().ok().map(str::to_owned))
                .collect();
            if let Some(session) = session.as_ref().filter(|_| !set_cookie.is_empty()) {
                session.store_cookies(&current, &set_cookie);
            }
            if matches!(response.status().as_u16(), 401 | 403) {
                return Err(FetchError::Login);
            }
            if !response.status().is_redirection() {
                return Ok(response);
            }
            current = download_redirect(
                scope,
                &current,
                response
                    .headers()
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or(FetchError::Invalid)?,
            )?;
        }
        Err(FetchError::Network)
    }
}

impl DownloadTransport for HttpTransport {
    fn probe<'a>(
        &'a self,
        session: Session,
        url: &'a Url,
        tasks: RuntimeTasks,
    ) -> FetchFuture<'a, u64> {
        Box::pin(async move {
            let response = self
                .request(&session, url, Scope::Lms, None, Some("bytes=0-0"), &tasks)
                .await?;
            let final_url = checked_response_url(Scope::Lms, &response)?;
            if is_login_url(&final_url) {
                return Err(FetchError::Login);
            }
            if !is_plugin_file_url(&final_url) || !response.status().is_success() {
                return Err(FetchError::Invalid);
            }
            Ok(response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.rsplit('/').next())
                .and_then(|value| value.parse().ok())
                .or_else(|| {
                    response
                        .headers()
                        .get(CONTENT_LENGTH)
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.parse().ok())
                })
                .or_else(|| response.content_length())
                .unwrap_or(0))
        })
    }

    fn download<'a>(
        &'a self,
        session: Session,
        url: &'a Url,
        file: &'a mut File,
        limit: Option<u64>,
        tasks: RuntimeTasks,
    ) -> FetchFuture<'a, Fetched> {
        Box::pin(async move {
            let mut response = self
                .request(&session, url, Scope::Lms, None, None, &tasks)
                .await?;
            let final_url = checked_response_url(Scope::Lms, &response)?;
            if is_login_url(&final_url) {
                return Err(FetchError::Login);
            }
            if !is_plugin_file_url(&final_url) || !response.status().is_success() {
                return Err(FetchError::Invalid);
            }
            match write_body(&mut response, file, limit, &tasks).await {
                Ok(BodyWritten::Whole) => Ok(Fetched::Saved),
                Ok(BodyWritten::TooLarge(bytes)) => Ok(Fetched::TooLarge(bytes)),
                Err(BodyError::Stopped) => Err(FetchError::Cancelled),
                // A course file's write that fails is a failed request, unlike
                // a school file's (`body_error`).
                Err(BodyError::Read | BodyError::Write(_)) => Err(FetchError::Network),
            }
        })
    }

    fn resolve<'a>(
        &'a self,
        session: Session,
        url: &'a Url,
        cmid: u64,
        module: &'a str,
        tasks: RuntimeTasks,
    ) -> FetchFuture<'a, ResolvedResource> {
        Box::pin(async move {
            let mut response = self
                .request(&session, url, Scope::Lms, None, None, &tasks)
                .await?;
            let final_url = checked_response_url(Scope::Lms, &response)?;
            if response.status().is_redirection() || is_login_url(&final_url) {
                return Err(FetchError::Login);
            }
            if !response.status().is_success() {
                return Err(FetchError::Network);
            }
            if is_plugin_file_url(&final_url) {
                return Ok(ResolvedResource::File {
                    url: final_url.into(),
                });
            }
            if final_url.path() != url.path()
                || final_url
                    .query_pairs()
                    .find(|(key, _)| key == "id")
                    .is_none_or(|(_, value)| value != cmid.to_string())
            {
                return Err(FetchError::Invalid);
            }
            if !response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("text/html"))
                || response
                    .content_length()
                    .is_some_and(|bytes| bytes > MAX_RESOURCE_PAGE)
            {
                return Ok(ResolvedResource::Unresolved);
            }
            let mut bytes = Vec::new();
            let written = write_body(&mut response, &mut bytes, Some(MAX_RESOURCE_PAGE), &tasks)
                .await
                .map_err(body_error)?;
            if written != BodyWritten::Whole {
                return Ok(ResolvedResource::Unresolved);
            }
            Ok(parse_resource_page(
                &String::from_utf8_lossy(&bytes),
                &final_url,
                module,
            ))
        })
    }

    fn school_file<'a>(
        &'a self,
        session: Session,
        url: &'a Url,
        referer: Option<&'a Url>,
        file: &'a mut File,
        tasks: RuntimeTasks,
    ) -> FetchFuture<'a, SchoolResponse> {
        Box::pin(async move {
            let mut response = self
                .request(&session, url, Scope::School, referer, None, &tasks)
                .await?;
            let final_url = checked_response_url(Scope::School, &response)?;
            let status = response.status();
            if Scope::School.signed_out(&final_url) {
                return Err(FetchError::Login);
            }
            if app_infra::http::host_failing(status.as_u16()) {
                return Err(FetchError::Network);
            }
            if !status.is_success() {
                return Err(FetchError::Invalid);
            }
            let answer = SchoolResponse {
                url: Some(final_url),
                disposition: response
                    .headers()
                    .get(CONTENT_DISPOSITION)
                    .map(|value| value.as_bytes().to_vec()),
                content_type: response
                    .headers()
                    .get(CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_owned),
            };
            write_body(&mut response, file, None, &tasks)
                .await
                .map_err(body_error)?;
            Ok(answer)
        })
    }
}

pub(super) fn download_redirect(
    scope: Scope,
    current: &Url,
    location: &str,
) -> Result<Url, FetchError> {
    let target = current.join(location).map_err(|_| FetchError::Invalid)?;
    // Recognize login before the allowlist check: an SSO redirect is a
    // renewable session, not a permanently invalid file URL.
    if automation_target(target.as_str()).is_some() && scope.signed_out(&target) {
        return Err(FetchError::Login);
    }
    if !scope.admits(&target) {
        return Err(FetchError::Invalid);
    }
    Ok(target)
}

fn checked_response_url(scope: Scope, response: &reqwest::Response) -> Result<Url, FetchError> {
    let url = Url::parse(response.url().as_str()).map_err(|_| FetchError::Invalid)?;
    scope.admits(&url).then_some(url).ok_or(FetchError::Invalid)
}

/// Which URLs a request may reach, checked on every redirect hop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Scope {
    /// Course files: the LMS only, always with its session.
    Lms,
    /// Files a school page hands over: any school host, with the session's
    /// cookies when the store holds some (public pages need none).
    School,
}

impl Scope {
    fn admits(self, url: &Url) -> bool {
        match self {
            Scope::Lms => is_lms_origin(url),
            Scope::School => school_file_url(url.as_str()).is_some(),
        }
    }

    /// A sign-in page instead of the file: the session is gone. A school
    /// file is never served by an identity provider, so any page there
    /// (GetAccess's resource list after a 教務Web timeout) counts.
    fn signed_out(self, url: &Url) -> bool {
        is_login_url(url)
            || (self == Scope::School
                && url
                    .host_str()
                    .is_some_and(|host| SchoolAuthProfile::for_auth_host(host).is_some()))
    }
}
