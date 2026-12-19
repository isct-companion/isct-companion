//! Cross-platform course material resolution, download and cache ownership.

use crate::{
    contracts::FolderFile,
    downloads::{Downloader, FetchError, Fetched, ResolvedResource},
    lifecycle::SchoolSite,
    school_browser::{automation_target, browsing_url, SchoolWebTarget},
};
use adpt_isct::lms::ResolvedFile;
use app_local::{
    files::storage::{describe, regular_file, LocalFile},
    store::DataStore,
};

use app_local::files::materials::cache_name;
pub(crate) use app_local::files::materials::{course_folder, material_path, purge_downloads};
#[allow(
    unused_imports,
    reason = "Keep the old path until the parallel crate moves land"
)]
pub(crate) use app_local::files::materials::{material_name, RemovedFiles};
pub use app_local::files::materials::{CourseKey, MaterialError};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use url::Url;

const MAX_AUTO_DOWNLOAD_BYTES: u64 = 1024 * 1024 * 1024;
const DEFAULT_AUTO_DOWNLOAD_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
enum LmsResourceKind {
    File,
    View { module: String, cmid: u64 },
}

/// What opening an LMS item or a link gives: every source has one answer, so
/// shells act on it and never guess from an error what the item was. `page`
/// is the LMS page an LMS source opens on, which a shell offers when it does
/// not show the file itself.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Material {
    Ready {
        file: LocalFile,
        page: SchoolWebTarget,
    },
    /// The file is not in the course folder and was not to be downloaded.
    Missing {
        page: SchoolWebTarget,
    },
    TooLarge {
        bytes: u64,
        page: SchoolWebTarget,
    },
    Folder {
        files: Vec<ResolvedFile>,
        page: SchoolWebTarget,
    },
    /// A downloaded ZIP small enough to show as a folder
    /// (`file_preview::archive::list`): its files open like any other source
    /// (`archive_entry_source`), each downloaded file of its own.
    Archive {
        file: LocalFile,
        files: Vec<ArchiveFile>,
        page: SchoolWebTarget,
    },
    /// A school page with an adapter, opened in the App's signed-in school
    /// web view of `site`: an LMS activity that is not a file (forum,
    /// feedback, page, an LTI tool, any module Core does not know), or a link
    /// to another school site.
    Page {
        site: SchoolSite,
        url: String,
    },
    /// A page outside the school sites: no school view is its own. The
    /// desktop reader shows it in the LMS view, where links out of the LMS
    /// land as well.
    External {
        url: String,
    },
    /// `page` is absent for a source that is not on the LMS.
    Failed {
        reason: MaterialFailure,
        page: Option<SchoolWebTarget>,
    },
}

/// A file inside an archive: its path there, the source it opens as, and
/// its unpacked size.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ArchiveFile {
    pub name: String,
    pub url: String,
    pub bytes: u64,
}

/// What follows an archive's source to name one of its files.
const ENTRY_MARK: &str = "#entry=";
/// A path inside an archive as it appears in a source: `/` stays readable.
const ENTRY_PATH: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// The source of the file `name` inside the archive at `archive`.
pub(crate) fn archive_entry_source(archive: &str, name: &str) -> String {
    format!(
        "{archive}{ENTRY_MARK}{}",
        percent_encoding::utf8_percent_encode(name, ENTRY_PATH)
    )
}

/// The archive's source and the path of the file inside it, for a source
/// `archive_entry_source` made.
fn archive_entry(source: &str) -> Option<(String, String)> {
    let (archive, name) = source.split_once(ENTRY_MARK)?;
    let name = percent_encoding::percent_decode_str(name)
        .decode_utf8()
        .ok()?;
    (!name.is_empty()).then(|| (archive.to_owned(), name.into_owned()))
}

/// A ZIP by its name; Core reads no other archive format.
fn is_zip(file: &LocalFile) -> bool {
    Path::new(&file.path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MaterialFailure {
    Login,
    Invalid,
    Network,
    Timeout,
    Cancelled,
    Unresolved,
    Denied,
}

#[derive(Clone)]
pub struct CourseMaterials {
    store: DataStore,
    root: PathBuf,
    downloads: Downloader,
}

impl CourseMaterials {
    pub(crate) fn new(store: DataStore, root: PathBuf, downloads: Downloader) -> Self {
        Self {
            store,
            root,
            downloads,
        }
    }

    /// What `source` opens as. `course` is the course's id; its folder keeps
    /// the file.
    pub async fn open(
        &self,
        course: String,
        source: String,
        download: bool,
        read_text: bool,
        limit: Option<u64>,
    ) -> Result<Material, MaterialError> {
        if let Some((archive, name)) = archive_entry(&source) {
            return self
                .open_entry(course, archive, name, source, download, read_text, limit)
                .await;
        }
        let material = self
            .open_with_priority(course, source.clone(), download, read_text, limit, true)
            .await?;
        Ok(match material {
            Material::Ready { file, page } if is_zip(&file) => {
                let path = PathBuf::from(&file.path);
                match blocking(move || Ok(crate::file_preview::archive::list(&path))).await? {
                    Some(entries) => Material::Archive {
                        files: entries
                            .into_iter()
                            .map(|entry| ArchiveFile {
                                url: archive_entry_source(&source, &entry.name),
                                name: entry.name,
                                bytes: entry.bytes,
                            })
                            .collect(),
                        file,
                        page,
                    },
                    None => Material::Ready { file, page },
                }
            }
            material => material,
        })
    }

    /// The file `name` of the archive `archive`, extracted next to it in the
    /// course folder the first time and kept as a downloaded file of its own
    /// (named after `source`), so cleanup and the file actions treat it like
    /// any other. `limit` bounds the archive's download and the file alike.
    #[allow(clippy::too_many_arguments)]
    async fn open_entry(
        &self,
        course: String,
        archive: String,
        name: String,
        source: String,
        download: bool,
        read_text: bool,
        limit: Option<u64>,
    ) -> Result<Material, MaterialError> {
        let material = self
            .open_with_priority(course, archive, download, false, limit, true)
            .await?;
        let Material::Ready { file, page } = material else {
            return Ok(material);
        };
        let zip = PathBuf::from(&file.path);
        let base = name.rsplit('/').next().unwrap_or_default().to_owned();
        let Some(directory) = zip.parent().map(Path::to_path_buf) else {
            return Ok(failed(MaterialFailure::Invalid, Some(page)));
        };
        let path = directory.join(cache_name(&base, &source));
        let opened = blocking(move || {
            use crate::file_preview::archive::{extract, Extracted};
            // Extracted once, again only when the archive was downloaded anew.
            let current = regular_file(&path)?
                && fs::metadata(&path)
                    .and_then(|entry| Ok(entry.modified()? >= fs::metadata(&zip)?.modified()?))
                    .unwrap_or(false);
            match if current {
                Extracted::Saved
            } else {
                extract(&zip, &name, &path, limit)?
            } {
                Extracted::Saved => {
                    let _ = fs::File::options()
                        .write(true)
                        .open(&path)
                        .and_then(|file| file.set_modified(SystemTime::now()));
                    Ok(Ok(describe(path, source, String::new(), true, read_text)?))
                }
                Extracted::TooLarge(bytes) => Ok(Err(Some(bytes))),
                Extracted::Missing => Ok(Err(None)),
            }
        })
        .await?;
        Ok(match opened {
            Ok(file) => Material::Ready { file, page },
            Err(Some(bytes)) => Material::TooLarge { bytes, page },
            // The archive changed and no longer has the file.
            Err(None) => failed(MaterialFailure::Unresolved, Some(page)),
        })
    }

    /// Prepare a material for the custom preview protocol. Explicit requests
    /// are unbounded and take the foreground download lane.
    pub async fn preview(
        &self,
        course: String,
        source: String,
        explicit: bool,
        foreground: bool,
    ) -> Result<Material, MaterialError> {
        let limit = if explicit {
            None
        } else {
            let materials = self.clone();
            Some(blocking(move || Ok(materials.automatic_download_limit())).await?)
        };
        self.open_with_priority(course, source, true, false, limit, foreground || explicit)
            .await
    }

    async fn open_with_priority(
        &self,
        course: String,
        source: String,
        download: bool,
        read_text: bool,
        limit: Option<u64>,
        foreground: bool,
    ) -> Result<Material, MaterialError> {
        let material = self
            .classify_and_open(course, &source, download, read_text, limit, foreground)
            .await?;
        if let Material::Failed { reason, .. } = &material {
            let parsed = Url::parse(&source).ok();
            let module = parsed.as_ref().map_or("-", module_of);
            log::info!(
                target: "app_core::course_materials",
                "material open failed module={module} reason={reason:?}"
            );
        }
        Ok(material)
    }

    /// The one decision of what an item does when opened. A source Core
    /// cannot read as a web address is corrupt data; an LMS address that is
    /// not a downloadable resource is its LMS page; any other link is a
    /// school page or the system browser (`link`).
    async fn classify_and_open(
        &self,
        course: String,
        source: &str,
        download: bool,
        read_text: bool,
        limit: Option<u64>,
        foreground: bool,
    ) -> Result<Material, MaterialError> {
        let Some(source_url) = browsing_url(source).and_then(|raw| Url::parse(&raw).ok()) else {
            log::error!(
                target: "app_core::course_materials",
                "material source is not a web address ({} bytes)",
                source.len()
            );
            return Ok(failed(MaterialFailure::Invalid, None));
        };
        if !adpt_isct::lms::is_lms_origin(&source_url) {
            return Ok(link(source));
        }
        // An LMS address that is not a download (forum, feedback, page, an LTI
        // tool, a module Core does not know, an address without an id) is
        // that LMS page, without a request.
        let Some((source_url, kind)) = lms_resource_url(source) else {
            return Ok(Material::Page {
                site: SchoolSite::ScienceLms,
                url: source_url.into(),
            });
        };
        // Whatever happens to the file, the item still opens on its LMS page.
        let page = SchoolWebTarget {
            site: SchoolSite::ScienceLms,
            url: source.to_owned(),
        };
        let lms_failed = |reason| failed(reason, Some(page.clone()));
        let source = source.to_owned();
        let url = match kind {
            LmsResourceKind::File => source_url,
            LmsResourceKind::View { module, cmid } => {
                let stored = {
                    let store = self.store.clone();
                    let source = source.clone();
                    blocking(move || Ok(store.lms_material_for_url(&source).ok().flatten())).await?
                };
                if module == "folder" {
                    if let Some(files) = stored_folder_files(stored.as_ref()) {
                        return Ok(Material::Folder { files, page });
                    }
                }
                let known = stored
                    .as_ref()
                    .and_then(|row| row.get("resourceUrl"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string);
                if let Some(known) = known {
                    match lms_resource_url(&known) {
                        Some((url, LmsResourceKind::File)) => url,
                        _ => return Ok(link(&known)),
                    }
                } else {
                    match self.downloads.resolve(&source_url, cmid, &module).await {
                        Ok(ResolvedResource::File { url }) => {
                            let Some((url_value, LmsResourceKind::File)) = lms_resource_url(&url)
                            else {
                                return Ok(lms_failed(MaterialFailure::Invalid));
                            };
                            self.remember_resource(cmid, &source, &url).await;
                            url_value
                        }
                        Ok(ResolvedResource::External { url }) => {
                            let material = link(&url);
                            if !matches!(material, Material::Failed { .. }) {
                                self.remember_resource(cmid, &source, &url).await;
                            }
                            return Ok(material);
                        }
                        Ok(ResolvedResource::Folder { files }) => {
                            if !valid_folder_files(&files) {
                                return Ok(lms_failed(MaterialFailure::Invalid));
                            }
                            let store = self.store.clone();
                            let (source, contract) = (source.clone(), folder_contract(&files));
                            // A cached folder listing is an optimization; failure is not fatal.
                            let _ = blocking(move || {
                                let _ = store.update_lms_folder_files(cmid, &source, &contract);
                                Ok(())
                            })
                            .await;
                            return Ok(Material::Folder { files, page });
                        }
                        Ok(ResolvedResource::Login) => {
                            return Ok(lms_failed(MaterialFailure::Login));
                        }
                        Ok(ResolvedResource::Unresolved) => {
                            return Ok(lms_failed(MaterialFailure::Unresolved));
                        }
                        Err(error) => return Ok(lms_failed(failure_of(error))),
                    }
                }
            }
        };

        // The course's folder, as the course page names it; a course that is
        // gone has no folder to keep the file in.
        let context = {
            let store = self.store.clone();
            blocking(move || Ok(course_folder(&store, &course))).await?
        };
        let Some(context) = context else {
            return Ok(lms_failed(MaterialFailure::Unresolved));
        };
        // Path checks canonicalize and stat under a user-chosen root (possibly a
        // network or cloud folder); keep them on a blocking worker.
        let (path, present) = {
            let (root, url) = (self.root.clone(), url.clone());
            blocking(move || {
                let path = material_path(&root, &context, &url)?;
                let present = regular_file(&path)?;
                Ok((path, present))
            })
            .await?
        };
        if !present {
            if !download {
                return Ok(Material::Missing { page });
            }
            let limit = bounded_download_limit(limit);
            match self
                .downloads
                .fetch(&url, path.clone(), limit, foreground)
                .await
            {
                Ok(Fetched::Saved) => {}
                Ok(Fetched::TooLarge(bytes)) => return Ok(Material::TooLarge { bytes, page }),
                Err(error) => return Ok(lms_failed(failure_of(error))),
            }
            let downloaded = path.clone();
            if !blocking(move || Ok(regular_file(&downloaded)?)).await? {
                return Err(MaterialError::Storage(
                    "Downloaded course material is unavailable".into(),
                ));
            }
        }
        let url = url.to_string();
        let file = blocking(move || {
            let _ = fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|file| file.set_modified(SystemTime::now()));
            Ok(describe(path, url, String::new(), true, read_text)?)
        })
        .await?;
        Ok(Material::Ready { file, page })
    }

    async fn remember_resource(&self, cmid: u64, source: &str, url: &str) {
        let store = self.store.clone();
        let (source, url) = (source.to_owned(), url.to_owned());
        // A remembered resolution is an optimization; failure is not fatal.
        let _ = blocking(move || {
            let _ = store.update_lms_resource_url(cmid, &source, &url);
            Ok(())
        })
        .await;
    }

    pub(crate) fn automatic_download_limit(&self) -> u64 {
        self.store
            .load_fields(&[])
            .ok()
            .and_then(|workspace| {
                workspace
                    .pointer("/settings/autoDownloadLimitMb")
                    .and_then(serde_json::Value::as_u64)
            })
            .map(|mb| mb.clamp(1, 1024) * 1024 * 1024)
            .unwrap_or(DEFAULT_AUTO_DOWNLOAD_BYTES)
    }
}

/// Filesystem and SQLite work runs on a blocking worker, never on an async
/// executor thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, MaterialError> + Send + 'static,
) -> Result<T, MaterialError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| MaterialError::Storage(error.to_string()))?
}

fn failed(reason: MaterialFailure, page: Option<SchoolWebTarget>) -> Material {
    Material::Failed { reason, page }
}

/// A link that is not an LMS resource: a school site with an adapter opens
/// in its signed-in web view; any other HTTPS page is `External`. Plain HTTP, embedded credentials or a port are refused, so a
/// school host over HTTP never becomes a page the web view then rejects.
fn link(raw: &str) -> Material {
    if let Some(site) = automation_target(raw).and_then(|url| SchoolSite::for_url(url.as_str())) {
        return Material::Page {
            site,
            url: raw.to_owned(),
        };
    }
    if safe_external_url(raw) {
        return Material::External {
            url: raw.to_owned(),
        };
    }
    failed(MaterialFailure::Invalid, None)
}

/// The LMS module an address belongs to (`mod/<module>/…`), `pluginfile`
/// for a file, else `-`; named in diagnostics only.
fn module_of(url: &Url) -> &str {
    let segments: Vec<&str> = url
        .path_segments()
        .map(Iterator::collect)
        .unwrap_or_default();
    if segments.contains(&"pluginfile.php") {
        return "pluginfile";
    }
    segments
        .windows(2)
        .find(|pair| pair[0] == "mod")
        .map_or("-", |pair| pair[1])
}

fn failure_of(error: FetchError) -> MaterialFailure {
    match error {
        FetchError::Login => MaterialFailure::Login,
        FetchError::Invalid => MaterialFailure::Invalid,
        FetchError::Network => MaterialFailure::Network,
        FetchError::Timeout => MaterialFailure::Timeout,
        FetchError::Cancelled => MaterialFailure::Cancelled,
        FetchError::WriteDenied => MaterialFailure::Denied,
    }
}

fn bounded_download_limit(limit: Option<u64>) -> Option<u64> {
    limit.map(|bytes| bytes.clamp(1, MAX_AUTO_DOWNLOAD_BYTES))
}

/// An LMS address Core downloads from: a `pluginfile.php` file, or the view
/// page of a resource, link or folder with its id. Anything else is not a
/// download (`lms_page`, `link`).
fn lms_resource_url(raw: &str) -> Option<(Url, LmsResourceKind)> {
    let url = Url::parse(raw).ok()?;
    if !adpt_isct::lms::is_lms_origin(&url) {
        return None;
    }
    let segments = url
        .path_segments()
        .map(Iterator::collect::<Vec<_>>)
        .unwrap_or_default();
    if segments.contains(&"pluginfile.php") {
        return Some((url, LmsResourceKind::File));
    }
    let [.., "mod", module @ ("resource" | "url" | "folder"), "view.php"] = segments.as_slice()
    else {
        return None;
    };
    let cmid = url
        .query_pairs()
        .find(|(key, _)| key == "id")
        .and_then(|(_, value)| value.parse::<u64>().ok())
        .filter(|value| *value > 0)?;
    let module = (*module).to_string();
    Some((url, LmsResourceKind::View { module, cmid }))
}

pub(crate) fn folder_contract(files: &[ResolvedFile]) -> Vec<FolderFile> {
    files
        .iter()
        .map(|file| FolderFile {
            name: file.name.clone(),
            url: file.url.clone(),
        })
        .collect()
}

pub(crate) fn stored_folder_files(row: Option<&serde_json::Value>) -> Option<Vec<ResolvedFile>> {
    let files: Vec<ResolvedFile> = serde_json::from_value(row?.get("folderFiles")?.clone()).ok()?;
    (!files.is_empty() && valid_folder_files(&files)).then_some(files)
}

fn valid_folder_files(files: &[ResolvedFile]) -> bool {
    files.iter().all(|file| {
        matches!(
            lms_resource_url(&file.url),
            Some((_, LmsResourceKind::File))
        )
    })
}

/// An outside page the system browser may open: HTTPS on the default port,
/// without embedded credentials.
fn safe_external_url(raw: &str) -> bool {
    Url::parse(raw).ok().is_some_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

#[cfg(test)]
#[path = "tests/course_materials.rs"]
mod tests;
