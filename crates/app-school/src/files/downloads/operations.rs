//! The three reads of a download, each an operation of a site session
//! (`session::run`): a course file, the file behind an LMS activity page, and
//! a file a school page handed over.

use super::{
    error::{task_error, write_error},
    transport::Session,
    Downloader, FetchError, Fetched, DOWNLOAD_TIMEOUT,
};
use crate::{
    files::handed_over::{self, SchoolFile, SchoolFileRequest},
    session::{Attempt, Operation, Permit},
};
use app_infra::{
    files::partial::{self, TempPath},
    http::BoxFuture,
};
use app_rules::school::lms::ResolvedResource;
use std::path::Path;
use url::Url;

/// A course file, as an operation of the LMS session.
pub(super) struct FetchFile<'a> {
    pub(super) downloader: &'a Downloader,
    pub(super) permit: &'a Permit,
    pub(super) url: &'a Url,
    pub(super) target: &'a Path,
    pub(super) limit: Option<u64>,
    pub(super) foreground: bool,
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

impl Downloader {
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
        let _target_turn = self
            .0
            .target_turns
            .take(target.to_path_buf(), &self.0.tasks)
            .await
            .map_err(task_error)?;
        if target.is_file() {
            return Ok(Fetched::Saved);
        }
        let _source_turn = self
            .0
            .source_turns
            .take(url.to_string(), &self.0.tasks)
            .await
            .map_err(task_error)?;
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
        let _lane = self
            .0
            .lanes
            .enter(size, foreground, &self.0.tasks)
            .await
            .map_err(task_error)?;
        let (mut file, temp) = self.0.partials.create(target).await.map_err(write_error)?;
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
                partial::finish(file).await.map_err(write_error)?;
                temp.rename_to(target).await.map_err(write_error)?;
                Ok(Fetched::Saved)
            }
        }
    }
}

/// An LMS activity page resolved to its file, as an operation.
pub(super) struct ResolveResource<'a> {
    pub(super) downloader: &'a Downloader,
    pub(super) url: &'a Url,
    pub(super) cmid: u64,
    pub(super) module: &'a str,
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
pub(super) struct SaveSchoolFile<'a> {
    pub(super) downloader: &'a Downloader,
    pub(super) url: &'a Url,
    pub(super) referer: Option<&'a Url>,
    pub(super) request: &'a SchoolFileRequest,
    pub(super) directory: &'a Path,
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

impl Downloader {
    pub(super) async fn school_file_once(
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
        let (mut file, temp) = self
            .0
            .partials
            .create(&directory.join("download"))
            .await
            .map_err(write_error)?;
        let answer = self
            .0
            .transport
            .school_file(session, url, referer, &mut file, self.0.tasks.clone())
            .await?;
        partial::finish(file).await.map_err(write_error)?;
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
}

/// Moves a finished staging file to the first free name in `directory`.
async fn publish(
    temp: TempPath,
    directory: &Path,
    name: &str,
    mime_type: String,
) -> Result<SchoolFile, FetchError> {
    let (path, name) = temp
        .take_free_name(directory, name)
        .await
        .map_err(write_error)?
        .ok_or(FetchError::WriteDenied)?;
    let viewer = {
        let (path, name, mime) = (path.clone(), name.clone(), mime_type.clone());
        tokio::task::spawn_blocking(move || {
            app_infra::files::viewer_of_file(&path, &name, Some(&mime))
        })
        .await
        .unwrap_or(app_rules::files::viewer::Viewer::External)
    };
    Ok(SchoolFile::Saved {
        path,
        name,
        mime_type,
        viewer,
    })
}
