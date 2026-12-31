//! Cross-platform course material resolution, download and cache ownership.

use app_infra::web_view::browsing_url;
use app_local::{
    files::{
        file_preview::archive::{self, Extracted},
        materials::{cache_name, course_folder, material_path, MaterialError},
        storage::{describe, regular_file, LocalFile},
    },
    store::{DataError, DataStore},
};
use app_rules::{
    school::{
        lms::{is_lms_origin, ResolvedFile, ResolvedResource},
        site::SchoolSite,
    },
    workspace::contracts::{FolderFile, Material as LmsItem},
};
use app_school::{
    browser::SchoolWebTarget,
    files::downloads::{Downloader, FetchError, Fetched},
    session::address::automation_target,
};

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
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "OpenedMaterial"))]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Material {
    Ready {
        file: LocalFile,
        page: SchoolWebTarget,
    },
    /// The file is not in the course folder and was not to be downloaded.
    Missing { page: SchoolWebTarget },
    TooLarge {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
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
    Page { site: SchoolSite, url: String },
    /// A page outside the school sites: no school view is its own. The
    /// desktop reader shows it in the LMS view, where links out of the LMS
    /// land as well.
    External { url: String },
    /// `page` is absent for a source that is not on the LMS.
    Failed {
        reason: MaterialFailure,
        page: Option<SchoolWebTarget>,
    },
}

/// A file inside an archive: its path there, the source it opens as, and
/// its unpacked size.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ArchiveFile {
    pub name: String,
    pub url: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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

/// How an item is to be opened.
#[derive(Clone)]
struct Opening {
    /// The course whose folder keeps the file.
    course: String,
    /// Whether to fetch a file that is not on this device.
    download: bool,
    /// Whether the answer carries the text of a text file.
    read_text: bool,
    /// The most bytes to download.
    limit: Option<u64>,
    /// Someone waits for it, so it takes the foreground download lane.
    foreground: bool,
}

impl CourseMaterials {
    pub(crate) fn new(store: DataStore, root: PathBuf, downloads: Downloader) -> Self {
        Self { store, root, downloads }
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
        let opening = Opening {
            course,
            download,
            read_text,
            limit,
            foreground: true,
        };
        if let Some((archive, name)) = archive_entry(&source) {
            return self.open_entry(opening, archive, name, source).await;
        }
        match self.open_source(&opening, &source).await? {
            Material::Ready { file, page } if is_zip(&file) => open_zip(file, page, &source).await,
            material => Ok(material),
        }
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
        let opening = Opening {
            course,
            download: true,
            read_text: false,
            limit,
            foreground: foreground || explicit,
        };
        self.open_source(&opening, &source).await
    }

    /// The file `name` of the archive `archive`, extracted next to it in the
    /// course folder the first time and kept as a downloaded file of its own
    /// (named after `source`), so cleanup and the file actions treat it like
    /// any other. The opening's limit bounds the archive's download and the
    /// file alike.
    async fn open_entry(
        &self,
        opening: Opening,
        archive: String,
        name: String,
        source: String,
    ) -> Result<Material, MaterialError> {
        let Opening { read_text, limit, .. } = opening;
        let whole = Opening { read_text: false, ..opening };
        let material = self.open_source(&whole, &archive).await?;
        let Material::Ready { file, page } = material else {
            return Ok(material);
        };

        let zip = PathBuf::from(&file.path);
        let base = name.rsplit('/').next().unwrap_or_default();
        let Some(path) = zip.parent().map(|dir| dir.join(cache_name(base, &source))) else {
            return Ok(failed(MaterialFailure::Invalid, Some(page)));
        };
        blocking(move || {
            // Extracted once, again only when the archive was downloaded anew.
            let extracted = if regular_file(&path)? && is_newer(&path, &zip) {
                Extracted::Saved
            } else {
                archive::extract(&zip, &name, &path, limit)?
            };
            Ok(match extracted {
                Extracted::Saved => {
                    let file = opened_file(path, source, read_text)?;
                    Material::Ready { file, page }
                }
                Extracted::TooLarge(bytes) => Material::TooLarge { bytes, page },
                // The archive changed and no longer has the file.
                Extracted::Missing => failed(MaterialFailure::Unresolved, Some(page)),
            })
        })
        .await
    }

    async fn open_source(
        &self,
        opening: &Opening,
        source: &str,
    ) -> Result<Material, MaterialError> {
        let material = self.classify_and_open(opening, source).await?;
        if let Material::Failed { reason, .. } = &material {
            let parsed = Url::parse(source).ok();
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
        opening: &Opening,
        source: &str,
    ) -> Result<Material, MaterialError> {
        let Some(address) = browsing_url(source).and_then(|raw| Url::parse(&raw).ok()) else {
            log::error!(
                target: "app_core::course_materials",
                "material source is not a web address ({} bytes)",
                source.len()
            );
            return Ok(failed(MaterialFailure::Invalid, None));
        };
        if !is_lms_origin(&address) {
            return Ok(link(source));
        }
        // An LMS address that is not a download (forum, feedback, page, an LTI
        // tool, a module Core does not know, an address without an id) is
        // that LMS page, without a request.
        let Some((address, kind)) = lms_resource_url(source) else {
            return Ok(Material::Page {
                site: SchoolSite::ScienceLms,
                url: address.into(),
            });
        };

        // Whatever happens to the file, the item still opens on its LMS page.
        let page = SchoolWebTarget {
            site: SchoolSite::ScienceLms,
            url: source.to_owned(),
        };
        let file = match kind {
            LmsResourceKind::File => address,
            LmsResourceKind::View { module, cmid } => {
                match self.look_behind(source, &address, &module, cmid).await? {
                    Behind::File(url) => url,
                    Behind::Folder(files) => return Ok(Material::Folder { files, page }),
                    Behind::Link(material) => return Ok(material),
                    Behind::Nothing(reason) => return Ok(failed(reason, Some(page))),
                }
            }
        };
        self.open_file(opening, file, page).await
    }

    /// What stands behind the view page of a resource, link or folder: as the
    /// store keeps it from an earlier read, else as the LMS says, which is
    /// kept for the next time.
    async fn look_behind(
        &self,
        source: &str,
        address: &Url,
        module: &str,
        cmid: u64,
    ) -> Result<Behind, MaterialError> {
        let known = self.known_item(source).await?;
        if module == "folder" {
            let files = known.as_ref().and_then(|item| item.folder_files.as_deref());
            if let Some(files) = files.and_then(stored_folder_files) {
                return Ok(Behind::Folder(files));
            }
        }
        if let Some(known) = known.and_then(|item| item.resource_url) {
            return Ok(match lms_resource_url(&known) {
                Some((url, LmsResourceKind::File)) => Behind::File(url),
                _ => Behind::Link(link(&known)),
            });
        }

        let resolved = match self.downloads.resolve(address, cmid, module).await {
            Ok(resolved) => resolved,
            Err(error) => return Ok(Behind::Nothing(failure_of(error))),
        };
        Ok(match resolved {
            ResolvedResource::File { url } => match lms_resource_url(&url) {
                Some((file, LmsResourceKind::File)) => {
                    self.remember_resource(cmid, source, &url).await;
                    Behind::File(file)
                }
                _ => Behind::Nothing(MaterialFailure::Invalid),
            },
            ResolvedResource::External { url } => {
                let material = link(&url);
                if !matches!(material, Material::Failed { .. }) {
                    self.remember_resource(cmid, source, &url).await;
                }
                Behind::Link(material)
            }
            ResolvedResource::Folder { files } if valid_folder_files(&files) => {
                self.remember_folder(cmid, source, &files).await;
                Behind::Folder(files)
            }
            ResolvedResource::Folder { .. } => Behind::Nothing(MaterialFailure::Invalid),
            ResolvedResource::Login => Behind::Nothing(MaterialFailure::Login),
            ResolvedResource::Unresolved => Behind::Nothing(MaterialFailure::Unresolved),
        })
    }

    /// The item the store keeps under the address `source`.
    async fn known_item(&self, source: &str) -> Result<Option<LmsItem>, MaterialError> {
        let (store, source) = (self.store.clone(), source.to_owned());
        blocking(move || {
            let row = store.lms_material_for_url(&source).ok().flatten();
            Ok(row.and_then(|row| serde_json::from_value(row).ok()))
        })
        .await
    }

    /// Opens the file at `url` from the course's folder, fetched first when it
    /// is not there.
    async fn open_file(
        &self,
        opening: &Opening,
        url: Url,
        page: SchoolWebTarget,
    ) -> Result<Material, MaterialError> {
        // The course's folder, as the course page names it; a course that is
        // gone has no folder to keep the file in.
        let (store, course) = (self.store.clone(), opening.course.clone());
        let folder = blocking(move || Ok(course_folder(&store, &course))).await?;
        let Some(folder) = folder else {
            return Ok(failed(MaterialFailure::Unresolved, Some(page)));
        };
        // Path checks canonicalize and stat under a user-chosen root (possibly a
        // network or cloud folder); keep them on a blocking worker.
        let (root, wanted) = (self.root.clone(), url.clone());
        let (path, present) = blocking(move || {
            let path = material_path(&root, &folder, &wanted)?;
            let present = regular_file(&path)?;
            Ok((path, present))
        })
        .await?;

        if !present {
            if !opening.download {
                return Ok(Material::Missing { page });
            }
            let limit = bounded_download_limit(opening.limit);
            let fetched = self
                .downloads
                .fetch(&url, path.clone(), limit, opening.foreground)
                .await;
            match fetched {
                Ok(Fetched::Saved) => {}
                Ok(Fetched::TooLarge(bytes)) => return Ok(Material::TooLarge { bytes, page }),
                Err(error) => return Ok(failed(failure_of(error), Some(page))),
            }
            let downloaded = path.clone();
            if !blocking(move || regular_file(&downloaded)).await? {
                return Err(MaterialError::Storage(
                    "Downloaded course material is unavailable".into(),
                ));
            }
        }

        let read_text = opening.read_text;
        let file = blocking(move || opened_file(path, url.into(), read_text)).await?;
        Ok(Material::Ready { file, page })
    }

    async fn remember_resource(&self, cmid: u64, source: &str, url: &str) {
        let (source, url) = (source.to_owned(), url.to_owned());
        self.remember(move |store| store.update_lms_resource_url(cmid, &source, &url))
            .await;
    }

    async fn remember_folder(&self, cmid: u64, source: &str, files: &[ResolvedFile]) {
        let (source, files) = (source.to_owned(), folder_contract(files));
        self.remember(move |store| store.update_lms_folder_files(cmid, &source, &files))
            .await;
    }

    /// Keeps what an item resolved to. It only spares the next request, so
    /// failing to is not fatal.
    async fn remember(
        &self,
        keep: impl FnOnce(&DataStore) -> Result<bool, DataError> + Send + 'static,
    ) {
        let store = self.store.clone();
        let _ = blocking(move || Ok(keep(&store).is_ok())).await;
    }

    pub(crate) fn automatic_download_limit(&self) -> u64 {
        self.store
            .load_fields(&[])
            .ok()
            .and_then(|workspace| workspace.settings.auto_download_limit_mb)
            .map(|mb| u64::from(mb).clamp(1, 1024) * 1024 * 1024)
            .unwrap_or(DEFAULT_AUTO_DOWNLOAD_BYTES)
    }
}

/// What the view page of an LMS item leads to.
enum Behind {
    File(Url),
    Folder(Vec<ResolvedFile>),
    /// Out of the LMS, or to another of its pages.
    Link(Material),
    Nothing(MaterialFailure),
}

/// A downloaded ZIP as its files, or as the file it is when it is too big to
/// show as a folder.
async fn open_zip(
    file: LocalFile,
    page: SchoolWebTarget,
    source: &str,
) -> Result<Material, MaterialError> {
    let path = PathBuf::from(&file.path);
    let Some(entries) = blocking(move || Ok(archive::list(&path))).await? else {
        return Ok(Material::Ready { file, page });
    };
    let files = entries.into_iter().map(|entry| ArchiveFile {
        url: archive_entry_source(source, &entry.name),
        name: entry.name,
        bytes: entry.bytes,
    });
    Ok(Material::Archive {
        files: files.collect(),
        file,
        page,
    })
}

/// Whether `path` was written after `other`. One that cannot be read was not.
fn is_newer(path: &Path, other: &Path) -> bool {
    let modified = |path: &Path| fs::metadata(path).and_then(|entry| entry.modified());
    match (modified(path), modified(other)) {
        (Ok(path), Ok(other)) => path >= other,
        _ => false,
    }
}

/// The file at `path` as it is shown. Opening it counts as its last use,
/// which cleanup goes by.
fn opened_file(path: PathBuf, source: String, read_text: bool) -> Result<LocalFile, MaterialError> {
    let _ = fs::File::options()
        .write(true)
        .open(&path)
        .and_then(|file| file.set_modified(SystemTime::now()));
    describe(path, source, String::new(), true, read_text)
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
        return Material::Page { site, url: raw.to_owned() };
    }
    if safe_external_url(raw) {
        return Material::External { url: raw.to_owned() };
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
    if !is_lms_origin(&url) {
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

fn folder_contract(files: &[ResolvedFile]) -> Vec<FolderFile> {
    files
        .iter()
        .map(|file| FolderFile {
            name: file.name.clone(),
            url: file.url.clone(),
        })
        .collect()
}

/// A folder's files as the store keeps them, unless one is no LMS file.
fn stored_folder_files(files: &[FolderFile]) -> Option<Vec<ResolvedFile>> {
    let files = files.iter().map(|file| ResolvedFile {
        name: file.name.clone(),
        url: file.url.clone(),
    });
    let files: Vec<_> = files.collect();
    (!files.is_empty() && valid_folder_files(&files)).then_some(files)
}

fn valid_folder_files(files: &[ResolvedFile]) -> bool {
    files
        .iter()
        .all(|file| matches!(lms_resource_url(&file.url), Some((_, LmsResourceKind::File))))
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
#[path = "../tests/course_files__materials.rs"]
mod tests;
