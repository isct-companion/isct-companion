//! The downloader: course files, the files behind LMS activity pages and the
//! files a school page hands over (`save_school_file`). Each is a read
//! operation of a site session (`session::run`): its requests carry that
//! session's cookies, a lost session is recovered once, and a file lands
//! under its name only while the account's permit holds.

mod error;
mod operations;
mod transport;

pub use error::FetchError;

use self::{
    error::{run_error, task_error},
    operations::{FetchFile, ResolveResource, SaveSchoolFile},
    transport::{DownloadTransport, HttpTransport},
};
use crate::{
    files::handed_over::{SchoolFile, SchoolFileRequest},
    session::{address::school_file_url, Operation, Permit, SchoolSessions, Site},
};
use app_infra::{
    files::partial::PartialFiles,
    tasks::{
        keyed::{Flights, Turns},
        lanes::Lanes,
        RuntimeTasks,
    },
    web_view::browsing_url,
};
use app_rules::school::lms::{is_lms_origin, ResolvedResource};
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Duration,
};
use url::Url;

const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);
/// A download's deadline, from its start: a sign-in, then the file.
const RUN_DEADLINE: Duration =
    Duration::from_secs(crate::session::SIGN_IN_DEADLINE.as_secs() + DOWNLOAD_TIMEOUT.as_secs());

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Fetched {
    Saved,
    TooLarge(u64),
}

#[derive(Clone)]
pub struct Downloader(Arc<DownloaderInner>);

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct FlightKey {
    target: PathBuf,
    limit: Option<u64>,
}

struct DownloaderInner {
    transport: Arc<dyn DownloadTransport>,
    sessions: OnceLock<SchoolSessions>,
    flights: Flights<FlightKey, Result<Fetched, FetchError>>,
    target_turns: Turns<PathBuf>,
    source_turns: Turns<String>,
    lanes: Lanes,
    tasks: RuntimeTasks,
    partials: PartialFiles,
}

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
            flights: Flights::default(),
            target_turns: Turns::default(),
            source_turns: Turns::default(),
            lanes: Lanes::default(),
            tasks: RuntimeTasks::default(),
            partials: PartialFiles::default(),
        }))
    }

    /// The school sessions downloads read with. Set once, by Core; never in
    /// a demo build, whose course files are all on disk already.
    #[cfg_attr(feature = "demo", allow(dead_code))]
    pub fn attach_sessions(&self, sessions: SchoolSessions) {
        let _ = self.0.sessions.set(sessions);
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
        let downloader = self.clone();
        let url = url.clone();
        let work = async move {
            let permit = downloader.permit(Site::Lms)?;
            let mut operation = FetchFile {
                downloader: &downloader,
                permit: &permit,
                url: &url,
                target: &target,
                limit,
                foreground,
            };
            downloader.run(Site::Lms, &mut operation, &permit).await
        };
        self.0
            .flights
            .join(key, &self.0.tasks, work)
            .await
            .map_err(task_error)?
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

    pub async fn shutdown(&self) {
        self.0.tasks.close();
        self.0.tasks.wait().await;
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
}

#[cfg(test)]
#[path = "../../tests/school__files__downloads.rs"]
mod tests;
