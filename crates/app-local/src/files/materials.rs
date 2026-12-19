//! Course folders, material cache names and cleanup, independent of downloads.
use super::storage::storage_dir;
use crate::store::DataStore;
use app_infra::files::{self, StorageError};
use app_rules::error::{Coded, ErrorCode as C};
use app_rules::views::course_detail::CourseKey;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use url::Url;

const MAX_RETENTION_DAYS: u64 = 3650;
/// An orphaned partial download of another process is reclaimed after this
/// long without writes; an active download keeps touching its file.
const STALE_PARTIAL_AGE: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, thiserror::Error)]
pub enum MaterialError {
    #[error("{0}")]
    Input(String),
    #[error("{0}")]
    Storage(String),
    /// The course folder refused the write; the message says how to allow it.
    #[error("{0}")]
    Denied(String),
}

impl From<StorageError> for MaterialError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::Input(message) => Self::Input(message),
            StorageError::Storage(message) => Self::Storage(message),
            StorageError::Denied(message) => Self::Denied(message),
        }
    }
}

/// The folder of course `id`, the one place a course's files and notes are
/// named. A course the school no longer lists keeps its folder until it is
/// deleted.
pub fn course_folder(store: &DataStore, id: &str) -> Option<CourseKey> {
    let workspace = store.load_fields(&["courses"]).ok()?;
    app_rules::workspace::records::array(&workspace, "courses")
        .iter()
        .find(|row| {
            app_rules::workspace::records::not_deleted(row)
                && app_rules::workspace::records::text(row, "id") == Some(id)
        })
        .and_then(app_rules::views::course_detail::files_of)
}

pub fn material_path(root: &Path, course: &CourseKey, url: &Url) -> Result<PathBuf, MaterialError> {
    let path = storage_dir(
        &crate::files::storage::material_root(root),
        &[&course.term, &course.course, "materials"],
    )?
    .join(material_name(url));
    if path.exists()
        && fs::symlink_metadata(&path)
            .map_err(storage_error)?
            .file_type()
            .is_symlink()
    {
        return Err(MaterialError::Storage("Cannot read symbolic link".into()));
    }
    Ok(path)
}

/// `<file name>-<digest>.<ext>` preserves the desktop cache byte-for-byte.
pub fn material_name(url: &Url) -> String {
    let segment = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .unwrap_or("file");
    let decoded = percent_encoding::percent_decode_str(segment).decode_utf8_lossy();
    cache_name(&decoded, url.as_str())
}

/// `<name>-<digest of key>.<ext>`: a downloaded file's name in the course
/// folder, which cleanup recognises (`is_material_cache_name`).
pub fn cache_name(decoded: &str, key: &str) -> String {
    let (stem, extension) = match decoded.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && extension.len() <= 12
                && extension
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric()) =>
        {
            (stem, Some(extension))
        }
        _ => (decoded, None),
    };
    let stem: String = stem
        .chars()
        .map(|character| {
            if character.is_control() || "/\\:".contains(character) {
                '_'
            } else {
                character
            }
        })
        .take(80)
        .collect();
    let digest = data_encoding::HEXLOWER.encode(&Sha256::digest(key));
    match extension {
        Some(extension) => format!(
            "{}-{}.{}",
            stem.trim(),
            &digest[..8],
            extension.to_ascii_lowercase()
        ),
        None => format!("{}-{}", stem.trim(), &digest[..8]),
    }
}

fn storage_error(error: impl std::fmt::Display + 'static) -> MaterialError {
    if files::denied(&error) {
        MaterialError::Denied(files::failure_text(error))
    } else {
        MaterialError::Storage(error.to_string())
    }
}

/// Removes stale cache files from the current and legacy material layouts,
/// and partial downloads orphaned by another (crashed or killed) process.
/// User notes, workspace files, symlinks and this process's partial downloads
/// are never traversed or removed.
pub(super) fn clean_materials(root: &Path, days: u64) -> Result<usize, MaterialError> {
    let age = Duration::from_secs(days.clamp(1, MAX_RETENTION_DAYS) * 24 * 60 * 60);
    let mut removed = 0;
    for directory in material_directories(root)? {
        removed += sweep_material_directory(&directory, Some(age), true)?.files;
    }
    Ok(removed)
}

/// Files a sweep removed, or would remove.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RemovedFiles {
    pub files: usize,
    pub bytes: u64,
}

/// The downloaded course files a reset removes, or with `delete` false would
/// remove: every material cache file and every partial download orphaned by
/// another process under `root`, whatever its age. Notes, workspaces,
/// symlinks and this process's partial downloads are never traversed or
/// removed.
pub fn purge_downloads(root: &Path, delete: bool) -> Result<RemovedFiles, MaterialError> {
    let mut removed = RemovedFiles::default();
    for directory in material_directories(root)? {
        let swept = sweep_material_directory(&directory, None, delete)?;
        removed.files += swept.files;
        removed.bytes += swept.bytes;
    }
    Ok(removed)
}

/// The `materials` folders of the material tree: `<term>/<course>/materials`,
/// and `<term>/<course>/<section>/materials`, where earlier releases
/// downloaded and whose files stay until a sweep removes them.
fn material_directories(root: &Path) -> Result<Vec<PathBuf>, MaterialError> {
    let root = crate::files::storage::material_root(root);
    if !root.exists() {
        return Ok(Vec::new());
    }
    let root = app_infra::files::canonical(&root).map_err(storage_error)?;
    let mut directories = Vec::new();
    for term in child_directories(&root)? {
        for course in child_directories(&term)? {
            directories.push(course.join("materials"));
            for section in child_directories(&course)? {
                if section.file_name().is_some_and(|name| {
                    matches!(
                        name.to_str(),
                        Some("materials" | "notes" | "deleted-notes" | "workspace" | "workspaces")
                    )
                }) {
                    continue;
                }
                directories.push(section.join("materials"));
            }
        }
    }
    Ok(directories)
}

fn child_directories(path: &Path) -> Result<Vec<PathBuf>, MaterialError> {
    let mut directories = Vec::new();
    for entry in fs::read_dir(path).map_err(storage_error)? {
        let entry = entry.map_err(storage_error)?;
        let metadata = entry.file_type().map_err(storage_error)?;
        if metadata.is_dir() && !metadata.is_symlink() {
            directories.push(entry.path());
        }
    }
    Ok(directories)
}

/// Cache files of one `materials` folder older than `age` (`None`: of any
/// age), and partial downloads another process left behind.
fn sweep_material_directory(
    path: &Path,
    age: Option<Duration>,
    delete: bool,
) -> Result<RemovedFiles, MaterialError> {
    let mut removed = RemovedFiles::default();
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return Ok(removed);
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Ok(removed);
    }
    for entry in fs::read_dir(path).map_err(storage_error)? {
        let entry = entry.map_err(storage_error)?;
        let file_type = entry.file_type().map_err(storage_error)?;
        let path = entry.path();
        if !file_type.is_file() {
            continue;
        }
        let orphaned_partial = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(app_rules::files::names::partial_download_owner)
            .map(|owner| owner != std::process::id());
        let limit = match orphaned_partial {
            Some(true) => Some(STALE_PARTIAL_AGE),
            Some(false) => continue,
            None if is_material_cache_name(&path) => age,
            None => continue,
        };
        let metadata = entry.metadata().ok();
        let stale = limit.is_none_or(|limit| {
            metadata
                .as_ref()
                .and_then(|metadata| metadata.modified().ok())
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|elapsed| elapsed > limit)
        });
        if !stale {
            continue;
        }
        if !delete || fs::remove_file(path).is_ok() {
            removed.files += 1;
            removed.bytes += metadata.map_or(0, |metadata| metadata.len());
        }
    }
    Ok(removed)
}

pub fn is_material_cache_name(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if name.ends_with(".part") || name.ends_with(".tmp") || name.contains(".part-") {
        return false;
    }
    has_digest_suffix(name)
        || name
            .rsplit_once('.')
            .is_some_and(|(stem, _)| has_digest_suffix(stem))
}

fn has_digest_suffix(value: &str) -> bool {
    value.rsplit_once('-').is_some_and(|(_, digest)| {
        digest.len() == 8
            && digest
                .chars()
                .all(|character| character.is_ascii_hexdigit())
    })
}

impl Coded for MaterialError {
    fn code(&self) -> C {
        match self {
            MaterialError::Input(_) => C::InvalidInput,
            MaterialError::Storage(_) => C::Storage,
            MaterialError::Denied(_) => C::WriteDenied,
        }
    }
}

#[cfg(test)]
#[path = "../tests/course_materials.rs"]
mod tests;
