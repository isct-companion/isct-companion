//! Authenticated LMS resource resolution and bounded file downloads, and the
//! school files a page hands over (`save_school_file`). Each is a read
//! operation of a site session (`session::run`): its requests carry
//! that session's cookies, a lost session is recovered once, and a file
//! lands under its name only while the account's permit holds.

use crate::{
    files::handed_over,
    files::handed_over::{SchoolFile, SchoolFileRequest},
    hosts::NetError,
    session::address::{automation_target, browsing_url, is_login_url, school_file_url},
    session::auth::SchoolAuthProfile,
    session::{
        AccountWait, Attempt, Blocked, OpError, Operation, Permit, RunError, SchoolSessions, Site,
    },
};
pub use adpt_isct::lms::ResolvedResource;
use adpt_isct::lms::{is_lms_origin, is_plugin_file_url, parse_resource_page};
use app_infra::http::{BoxFuture, USER_AGENT};
use app_infra::tasks::RuntimeTasks;
use reqwest::header::{
    CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, COOKIE, LOCATION, RANGE,
    REFERER, SET_COOKIE,
};
use std::{
    collections::HashMap,
    ffi::OsString,
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock, Weak,
    },
    time::Duration,
};
use tokio::{
    fs::{File, OpenOptions},
    io::AsyncWriteExt,
    sync::{watch, Notify, Semaphore},
};
use url::Url;

const SMALL_FILE: u64 = 2 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);
/// A download's deadline, from its start: a sign-in, then the file.
const RUN_DEADLINE: Duration =
    Duration::from_secs(crate::session::SIGN_IN_DEADLINE.as_secs() + DOWNLOAD_TIMEOUT.as_secs());
const MAX_RESOURCE_PAGE: u64 = 1_000_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Fetched {
    Saved,
    TooLarge(u64),
}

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
    #[error("{}", app_infra::files::WRITE_DENIED)]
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
fn run_error(error: RunError<FetchError>) -> FetchError {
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
fn session_error(error: NetError) -> FetchError {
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
fn write_error(error: std::io::Error) -> FetchError {
    if app_infra::files::denied(&error) {
        FetchError::WriteDenied
    } else {
        FetchError::Network
    }
}

type FetchFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, FetchError>> + Send + 'a>>;

/// Which URLs a request may reach, checked on every redirect hop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Scope {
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

/// What the school answered for a file Core streamed into the staging file.
#[derive(Clone, Debug, Default)]
struct SchoolResponse {
    url: Option<Url>,
    disposition: Option<Vec<u8>>,
    content_type: Option<String>,
}

/// The cookies of a file request: a site session's attempt, or none for a
/// file on a public school page.
type Session = Option<Attempt>;

trait DownloadTransport: Send + Sync {
    fn probe<'a>(
        &'a self,
        session: Session,
        url: &'a Url,
        tasks: RuntimeTasks,
    ) -> FetchFuture<'a, u64>;

    /// Streams the LMS file at `url` into `file`. The downloader makes what
    /// was written durable before the file lands (`landed`).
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
    /// downloader makes what was written durable (`landed`).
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
struct HttpTransport {
    clients: Mutex<HashMap<String, reqwest::Client>>,
}

impl HttpTransport {
    fn client(&self, url: &Url) -> Result<reqwest::Client, FetchError> {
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

fn download_redirect(scope: Scope, current: &Url, location: &str) -> Result<Url, FetchError> {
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
            let mut written = 0_u64;
            loop {
                let chunk = tokio::select! {
                    _ = tasks.closed() => return Err(FetchError::Cancelled),
                    chunk = response.chunk() => chunk.map_err(|_| FetchError::Network)?,
                };
                let Some(chunk) = chunk else { break };
                written = written.saturating_add(chunk.len() as u64);
                if limit.is_some_and(|limit| written > limit) {
                    return Ok(Fetched::TooLarge(written));
                }
                file.write_all(&chunk)
                    .await
                    .map_err(|_| FetchError::Network)?;
            }
            Ok(Fetched::Saved)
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
            loop {
                let chunk = tokio::select! {
                    _ = tasks.closed() => return Err(FetchError::Cancelled),
                    chunk = response.chunk() => chunk.map_err(|_| FetchError::Network)?,
                };
                let Some(chunk) = chunk else { break };
                if bytes.len().saturating_add(chunk.len()) > MAX_RESOURCE_PAGE as usize {
                    return Ok(ResolvedResource::Unresolved);
                }
                bytes.extend_from_slice(&chunk);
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
            loop {
                let chunk = tokio::select! {
                    _ = tasks.closed() => return Err(FetchError::Cancelled),
                    chunk = response.chunk() => chunk.map_err(|_| FetchError::Network)?,
                };
                let Some(chunk) = chunk else { break };
                file.write_all(&chunk).await.map_err(write_error)?;
            }
            Ok(answer)
        })
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct FlightKey {
    target: PathBuf,
    limit: Option<u64>,
}

struct Flight {
    result: watch::Sender<Option<Result<Fetched, FetchError>>>,
}

#[derive(Default)]
struct SmallPoolState {
    active: usize,
    foreground_waiters: usize,
}

#[derive(Default)]
struct SmallPool {
    state: Mutex<SmallPoolState>,
    changed: Notify,
}

struct SmallPermit(Arc<SmallPool>);

impl Drop for SmallPermit {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.state.lock() {
            state.active = state.active.saturating_sub(1);
        }
        self.0.changed.notify_waiters();
    }
}

struct ForegroundWaiter {
    pool: Arc<SmallPool>,
    registered: bool,
}

impl Drop for ForegroundWaiter {
    fn drop(&mut self) {
        if !self.registered {
            return;
        }
        if let Ok(mut state) = self.pool.state.lock() {
            state.foreground_waiters = state.foreground_waiters.saturating_sub(1);
        }
        self.pool.changed.notify_waiters();
    }
}

impl SmallPool {
    async fn acquire(
        self: &Arc<Self>,
        foreground: bool,
        tasks: &RuntimeTasks,
    ) -> Result<SmallPermit, FetchError> {
        let mut waiter = ForegroundWaiter {
            pool: self.clone(),
            registered: false,
        };
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            // `notified()` alone is lazy. Enable it before inspecting state so
            // notify_waiters cannot be lost between the check and the await.
            changed.as_mut().enable();
            {
                let mut state = self.state.lock().map_err(|_| FetchError::Network)?;
                if state.active < 4 && (foreground || state.foreground_waiters == 0) {
                    state.active += 1;
                    if waiter.registered {
                        state.foreground_waiters = state.foreground_waiters.saturating_sub(1);
                        waiter.registered = false;
                    }
                    return Ok(SmallPermit(self.clone()));
                }
                if foreground && !waiter.registered {
                    state.foreground_waiters += 1;
                    waiter.registered = true;
                }
            }
            tokio::select! {
                _ = tasks.closed() => return Err(FetchError::Cancelled),
                _ = &mut changed => {}
            }
        }
    }
}

/// The process that wrote a partial download temp file named
/// `<target>.part-<pid>-<sequence>` (see `create_temp`). Partials of another
/// process were orphaned by a crash or OS kill; cleanup reclaims them.
pub fn partial_download_owner(name: &str) -> Option<u32> {
    let (_, suffix) = name.rsplit_once(".part-")?;
    let (pid, sequence) = suffix.split_once('-')?;
    sequence.parse::<u64>().ok()?;
    pid.parse().ok()
}

struct TempPath {
    path: PathBuf,
    armed: bool,
}

impl TempPath {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempPath {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

struct DownloaderInner {
    transport: Arc<dyn DownloadTransport>,
    sessions: OnceLock<SchoolSessions>,
    flights: tokio::sync::Mutex<HashMap<FlightKey, Arc<Flight>>>,
    target_locks: Mutex<HashMap<PathBuf, Weak<tokio::sync::Mutex<()>>>>,
    source_locks: Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>,
    small: Arc<SmallPool>,
    large: Arc<Semaphore>,
    tasks: RuntimeTasks,
    temp_sequence: AtomicU64,
}

#[derive(Clone)]
pub struct Downloader(Arc<DownloaderInner>);

impl Default for Downloader {
    fn default() -> Self {
        Self::with_transport(Arc::new(HttpTransport::default()))
    }
}

impl Downloader {
    fn with_transport(transport: Arc<dyn DownloadTransport>) -> Self {
        Self(Arc::new(DownloaderInner {
            transport,
            sessions: OnceLock::new(),
            flights: tokio::sync::Mutex::new(HashMap::new()),
            target_locks: Mutex::new(HashMap::new()),
            source_locks: Mutex::new(HashMap::new()),
            small: Arc::new(SmallPool::default()),
            large: Arc::new(Semaphore::new(1)),
            tasks: RuntimeTasks::default(),
            temp_sequence: AtomicU64::new(1),
        }))
    }

    /// The school sessions downloads read with. Set once, by Core; never in
    /// a demo build, whose course files are all on disk already.
    #[cfg_attr(feature = "demo", allow(dead_code))]
    pub fn attach_sessions(&self, sessions: SchoolSessions) {
        let _ = self.0.sessions.set(sessions);
    }

    /// Runs `operation` on `site`'s session within the download deadline.
    async fn run<O: Operation<Error = FetchError>>(
        &self,
        site: Site,
        operation: &mut O,
        permit: &Permit,
    ) -> Result<O::Output, FetchError> {
        let sessions = self.0.sessions.get().ok_or(FetchError::Login)?;
        let deadline = tokio::time::Instant::now() + RUN_DEADLINE;
        tokio::select! {
            _ = self.0.tasks.closed() => Err(FetchError::Cancelled),
            ran = sessions.run(site, permit, deadline, operation) => ran.map_err(run_error),
        }
    }

    fn permit(&self, site: Site) -> Result<Permit, FetchError> {
        self.0
            .sessions
            .get()
            .ok_or(FetchError::Login)?
            .permit(site.profile())
            .ok_or(FetchError::Cancelled)
    }

    pub async fn fetch(
        &self,
        url: &Url,
        target: PathBuf,
        limit: Option<u64>,
        foreground: bool,
    ) -> Result<Fetched, FetchError> {
        if self.0.tasks.is_closed() {
            return Err(FetchError::Cancelled);
        }
        if target.is_file() {
            return Ok(Fetched::Saved);
        }
        if !is_lms_origin(url) {
            return Err(FetchError::Invalid);
        }
        let key = FlightKey {
            target: target.clone(),
            limit,
        };
        let (flight, leader) = {
            let mut flights = self.0.flights.lock().await;
            if let Some(flight) = flights.get(&key) {
                (flight.clone(), false)
            } else {
                let (result, _) = watch::channel(None);
                let flight = Arc::new(Flight { result });
                flights.insert(key.clone(), flight.clone());
                (flight, true)
            }
        };
        let mut result = flight.result.subscribe();
        if leader {
            let downloader = self.clone();
            let worker_url = url.clone();
            let worker_flight = flight.clone();
            let worker_key = key.clone();
            if !self.0.tasks.spawn(async move {
                let work_downloader = downloader.clone();
                let outcome = match tokio::spawn(async move {
                    let permit = work_downloader.permit(Site::Lms)?;
                    let mut operation = FetchFile {
                        downloader: &work_downloader,
                        permit: &permit,
                        url: &worker_url,
                        target: &target,
                        limit,
                        foreground,
                    };
                    work_downloader
                        .run(Site::Lms, &mut operation, &permit)
                        .await
                })
                .await
                {
                    Ok(outcome) => outcome,
                    Err(error) if error.is_panic() => Err(FetchError::Network),
                    Err(_) => Err(FetchError::Cancelled),
                };
                downloader.0.flights.lock().await.remove(&worker_key);
                // Remove the completed flight before publishing its result so
                // a retry begun by a woken caller always starts fresh work.
                let _ = worker_flight.result.send_replace(Some(outcome));
            }) {
                self.0.flights.lock().await.remove(&key);
                return Err(FetchError::Cancelled);
            }
        }
        loop {
            if let Some(value) = result.borrow().clone() {
                return value;
            }
            tokio::select! {
                _ = self.0.tasks.closed() => {
                    if let Some(value) = result.borrow().clone() { return value; }
                    return Err(FetchError::Cancelled);
                }
                changed = result.changed() => {
                    if changed.is_err() { return Err(FetchError::Cancelled); }
                }
            }
        }
    }

    /// One attempt at a file: a new temporary file each time, renamed to
    /// `target` only once complete and while `permit` holds.
    async fn fetch_once(
        &self,
        session: Attempt,
        permit: &Permit,
        url: &Url,
        target: &Path,
        limit: Option<u64>,
        foreground: bool,
    ) -> Result<Fetched, FetchError> {
        let target_lock = keyed_lock(&self.0.target_locks, target.to_path_buf())?;
        let _target_turn = cancellable_lock(target_lock, &self.0.tasks).await?;
        if target.is_file() {
            return Ok(Fetched::Saved);
        }
        let source_lock = keyed_lock(&self.0.source_locks, url.to_string())?;
        let _source_turn = cancellable_lock(source_lock, &self.0.tasks).await?;
        if target.is_file() {
            return Ok(Fetched::Saved);
        }
        let size = tokio::select! {
            _ = self.0.tasks.closed() => return Err(FetchError::Cancelled),
            outcome = self.0.transport.probe(Some(session.clone()), url, self.0.tasks.clone()) => outcome?,
        };
        if limit.is_some_and(|limit| size > limit) {
            return Ok(Fetched::TooLarge(size));
        }
        let (_small, _large) = if uses_small_lane(size) {
            (
                Some(self.0.small.acquire(foreground, &self.0.tasks).await?),
                None,
            )
        } else {
            let permit = tokio::select! {
                _ = self.0.tasks.closed() => return Err(FetchError::Cancelled),
                permit = self.0.large.clone().acquire_owned() => {
                    permit.map_err(|_| FetchError::Cancelled)?
                }
            };
            (None, Some(permit))
        };
        let (mut file, mut temp) = self.create_temp(target).await?;
        let outcome = tokio::select! {
            _ = self.0.tasks.closed() => Err(FetchError::Cancelled),
            outcome = tokio::time::timeout(
                DOWNLOAD_TIMEOUT,
                self.0.transport.download(Some(session), url, &mut file, limit, self.0.tasks.clone()),
            ) => outcome.map_err(|_| FetchError::Timeout)?,
        };
        match outcome? {
            Fetched::TooLarge(bytes) => Ok(Fetched::TooLarge(bytes)),
            Fetched::Saved => {
                if target.is_file() {
                    return Ok(Fetched::Saved);
                }
                // A sign-out or reset since the download began: the file
                // does not land.
                if permit.is_cancelled() {
                    return Err(FetchError::Cancelled);
                }
                landed(file).await?;
                tokio::fs::rename(&temp.path, target)
                    .await
                    .map_err(write_error)?;
                temp.disarm();
                Ok(Fetched::Saved)
            }
        }
    }

    async fn create_temp(&self, target: &Path) -> Result<(File, TempPath), FetchError> {
        let base = target
            .file_name()
            .map(|name| name.to_os_string())
            .unwrap_or_else(|| OsString::from("download"));
        for _ in 0..16 {
            let sequence = self.0.temp_sequence.fetch_add(1, Ordering::Relaxed);
            let mut name = base.clone();
            name.push(format!(".part-{}-{sequence}", std::process::id()));
            let path = target.with_file_name(name);
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .await
            {
                Ok(file) => return Ok((file, TempPath { path, armed: true })),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(write_error(error)),
            }
        }
        Err(FetchError::Network)
    }

    pub async fn resolve(
        &self,
        url: &Url,
        cmid: u64,
        module: &str,
    ) -> Result<ResolvedResource, FetchError> {
        if self.0.tasks.is_closed() {
            return Err(FetchError::Cancelled);
        }
        if !is_lms_origin(url) {
            return Err(FetchError::Invalid);
        }
        let url = url.clone();
        let module = module.to_owned();
        let downloader = self.clone();
        self.0
            .tasks
            .run(async move {
                let permit = downloader.permit(Site::Lms)?;
                let mut operation = ResolveResource {
                    downloader: &downloader,
                    url: &url,
                    cmid,
                    module: &module,
                };
                downloader.run(Site::Lms, &mut operation, &permit).await
            })
            .await
            .map_err(|_| FetchError::Cancelled)?
    }

    /// Saves a file a school page handed over into `directory`, the shell's
    /// staging folder, under the name Core gives it
    /// (`handed_over::file_name`). The shell moves it to the person's
    /// downloads. A file off the school hosts is answered `External` and never
    /// fetched. A file of the LMS or 教務Web is read with Core's session of
    /// that site, never the web view's; a file of a public school page with
    /// no cookies.
    pub async fn save_school_file(
        &self,
        request: SchoolFileRequest,
        directory: PathBuf,
    ) -> Result<SchoolFile, FetchError> {
        if self.0.tasks.is_closed() {
            return Err(FetchError::Cancelled);
        }
        let Some(url) = school_file_url(&request.url) else {
            return browsing_url(&request.url)
                .map(|url| SchoolFile::External { url })
                .ok_or(FetchError::Invalid);
        };
        let referer = request
            .referer
            .as_deref()
            .and_then(|raw| Url::parse(raw).ok())
            .filter(|referer| referer.scheme() == "https");
        let downloader = self.clone();
        let worker_tasks = self.0.tasks.clone();
        self.0
            .tasks
            .run(async move {
                let Some(site) = Site::for_url(&url) else {
                    return tokio::select! {
                        _ = worker_tasks.closed() => Err(FetchError::Cancelled),
                        outcome = tokio::time::timeout(
                            DOWNLOAD_TIMEOUT,
                            downloader.school_file_once(None, &url, referer.as_ref(), &request, &directory),
                        ) => outcome.map_err(|_| FetchError::Timeout)?,
                    };
                };
                let permit = downloader.permit(site)?;
                let mut operation = SaveSchoolFile {
                    downloader: &downloader,
                    url: &url,
                    referer: referer.as_ref(),
                    request: &request,
                    directory: &directory,
                };
                downloader.run(site, &mut operation, &permit).await
            })
            .await
            .map_err(|_| FetchError::Cancelled)?
    }

    async fn school_file_once(
        &self,
        session: Session,
        url: &Url,
        referer: Option<&Url>,
        request: &SchoolFileRequest,
        directory: &Path,
    ) -> Result<SchoolFile, FetchError> {
        tokio::fs::create_dir_all(directory)
            .await
            .map_err(write_error)?;
        handed_over::sweep_staging(directory);
        let (mut file, temp) = self.create_temp(&directory.join("download")).await?;
        let answer = self
            .0
            .transport
            .school_file(session, url, referer, &mut file, self.0.tasks.clone())
            .await?;
        landed(file).await?;
        // The bare type (`application/pdf`), as a file store records it.
        let essence = |value: &str| {
            let essence = value.split(';').next().unwrap_or("").trim();
            (!essence.is_empty()).then(|| essence.to_ascii_lowercase())
        };
        let mime_type = answer
            .content_type
            .as_deref()
            .and_then(essence)
            .or_else(|| request.mime_type.as_deref().and_then(essence))
            .unwrap_or_else(|| "application/octet-stream".into());
        // An HTML page where the engine saw a file is a sign-in or error
        // page; the person keeps the page they are on.
        if mime_type == "text/html"
            && request.mime_type.as_deref().and_then(essence).as_deref() != Some("text/html")
        {
            return Err(FetchError::Invalid);
        }
        let name = handed_over::file_name(
            answer
                .disposition
                .as_deref()
                .or(request.content_disposition.as_deref().map(str::as_bytes)),
            answer.url.as_ref().unwrap_or(url),
            Some(&mime_type),
        );
        publish(temp, directory, &name, mime_type).await
    }

    pub async fn shutdown(&self) {
        self.0.tasks.close();
        self.0.tasks.wait().await;
    }
}

/// Waits until what a transport wrote is in the file and on disk, before
/// the file is renamed into place and its waiters are told. A tokio `File`
/// answers a write once the bytes are handed to a blocking thread, so
/// without this a caller could read the finished file before they land.
async fn landed(mut file: File) -> Result<(), FetchError> {
    file.flush().await.map_err(write_error)?;
    file.sync_all().await.map_err(write_error)
}

/// Moves a finished staging file to the first free name in `directory`. The
/// name is taken by creating its file (`create_new`), so two files of one
/// name that finish together get two names; the rename then replaces that
/// empty file.
async fn publish(
    mut temp: TempPath,
    directory: &Path,
    name: &str,
    mime_type: String,
) -> Result<SchoolFile, FetchError> {
    for candidate in app_rules::files::names::name_candidates(name) {
        let path = directory.join(&candidate);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await
        {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(write_error(error)),
        }
        if let Err(error) = tokio::fs::rename(&temp.path, &path).await {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(write_error(error));
        }
        temp.disarm();
        let viewer = {
            let (path, name, mime) = (path.clone(), candidate.clone(), mime_type.clone());
            tokio::task::spawn_blocking(move || {
                app_infra::files::viewer_of_file(&path, &name, Some(&mime))
            })
            .await
            .unwrap_or(app_rules::files::viewer::Viewer::External)
        };
        return Ok(SchoolFile::Saved {
            path,
            name: candidate,
            mime_type,
            viewer,
        });
    }
    Err(FetchError::WriteDenied)
}

/// A course file, as an operation of the LMS session.
struct FetchFile<'a> {
    downloader: &'a Downloader,
    permit: &'a Permit,
    url: &'a Url,
    target: &'a Path,
    limit: Option<u64>,
    foreground: bool,
}

impl Operation for FetchFile<'_> {
    type Output = Fetched;
    type Error = FetchError;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<Fetched, FetchError>> {
        Box::pin(self.downloader.fetch_once(
            attempt,
            self.permit,
            self.url,
            self.target,
            self.limit,
            self.foreground,
        ))
    }
}

/// An LMS activity page resolved to its file, as an operation.
struct ResolveResource<'a> {
    downloader: &'a Downloader,
    url: &'a Url,
    cmid: u64,
    module: &'a str,
}

impl Operation for ResolveResource<'_> {
    type Output = ResolvedResource;
    type Error = FetchError;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<ResolvedResource, FetchError>> {
        let tasks = self.downloader.0.tasks.clone();
        Box::pin(async move {
            tokio::select! {
                _ = tasks.closed() => Err(FetchError::Cancelled),
                resolved = self.downloader.0.transport.resolve(Some(attempt), self.url, self.cmid, self.module, tasks.clone()) => resolved,
            }
        })
    }
}

/// A file a school page handed over, as an operation of its site's session.
struct SaveSchoolFile<'a> {
    downloader: &'a Downloader,
    url: &'a Url,
    referer: Option<&'a Url>,
    request: &'a SchoolFileRequest,
    directory: &'a Path,
}

impl Operation for SaveSchoolFile<'_> {
    type Output = SchoolFile;
    type Error = FetchError;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<SchoolFile, FetchError>> {
        Box::pin(async move {
            tokio::time::timeout(
                DOWNLOAD_TIMEOUT,
                self.downloader.school_file_once(
                    Some(attempt),
                    self.url,
                    self.referer,
                    self.request,
                    self.directory,
                ),
            )
            .await
            .map_err(|_| FetchError::Timeout)?
        })
    }
}

fn uses_small_lane(size: u64) -> bool {
    size > 0 && size <= SMALL_FILE
}

fn keyed_lock<K: Eq + std::hash::Hash + Clone>(
    locks: &Mutex<HashMap<K, Weak<tokio::sync::Mutex<()>>>>,
    key: K,
) -> Result<Arc<tokio::sync::Mutex<()>>, FetchError> {
    let mut locks = locks.lock().map_err(|_| FetchError::Network)?;
    locks.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = locks.get(&key).and_then(Weak::upgrade) {
        Ok(lock)
    } else {
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        locks.insert(key, Arc::downgrade(&lock));
        Ok(lock)
    }
}

async fn cancellable_lock(
    lock: Arc<tokio::sync::Mutex<()>>,
    tasks: &RuntimeTasks,
) -> Result<tokio::sync::OwnedMutexGuard<()>, FetchError> {
    tokio::select! {
        _ = tasks.closed() => Err(FetchError::Cancelled),
        guard = lock.lock_owned() => Ok(guard),
    }
}

fn checked_response_url(scope: Scope, response: &reqwest::Response) -> Result<Url, FetchError> {
    let url = Url::parse(response.url().as_str()).map_err(|_| FetchError::Invalid)?;
    scope.admits(&url).then_some(url).ok_or(FetchError::Invalid)
}

#[cfg(test)]
#[path = "../tests/school__files__downloads.rs"]
mod tests;
