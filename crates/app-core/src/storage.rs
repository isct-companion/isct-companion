//! Course storage path primitives shared by notes, materials and assignment
//! workspaces: safe folder components, canonical-root checks, file
//! descriptions and atomic writes. Download policy stays in `course_materials`.
//!
//! A course-files root holds two trees, so each can be opened, cleaned or
//! handed to an editor on its own:
//!
//! ```text
//! <root>/material/<term>/<course>/materials/…            downloads, cleanable
//! <root>/material/<term>/<course>/<section>/notes/…      notes, never cleaned
//! <root>/workspace/<term>/<course>/<assignment>/…        assignment workspaces
//! ```

use crate::file_preview::Viewer;
use serde::Serialize;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// Downloaded materials, with the notes beside them.
pub(crate) const MATERIAL_TREE: &str = "material";
/// Assignment workspaces.
#[cfg(feature = "desktop-workspaces")]
pub(crate) const WORKSPACE_TREE: &str = "workspace";

/// The real path of `path`. Every root check and every path Core hands out
/// goes through here, so the two keep one spelling. On Windows that is the
/// plain `C:\…` one wherever it names the same file (`dunce`): the `\\?\`
/// form `fs::canonicalize` gives does not open in Explorer or most programs.
pub(crate) fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    #[cfg(windows)]
    return dunce::canonicalize(path);
    #[cfg(not(windows))]
    path.canonicalize()
}

/// A path a shell gave back, in the spelling `canonical` gives: releases
/// before it handed out `\\?\` paths on Windows.
pub(crate) fn plain(path: &Path) -> &Path {
    #[cfg(windows)]
    return dunce::simplified(path);
    #[cfg(not(windows))]
    path
}

/// `<root>/material`.
pub fn material_root(root: &Path) -> PathBuf {
    root.join(MATERIAL_TREE)
}

/// `<root>/workspace`.
#[cfg(feature = "desktop-workspaces")]
pub fn workspace_root(root: &Path) -> PathBuf {
    root.join(WORKSPACE_TREE)
}

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum StorageError {
    #[error("{0}")]
    Input(String),
    #[error("{0}")]
    Storage(String),
    /// The system refused access; the message says how to allow it.
    #[error("{0}")]
    Denied(String),
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalFile {
    pub id: String,
    pub name: String,
    pub section: String,
    pub path: String,
    pub bytes: u64,
    pub cached: bool,
    pub text: Option<String>,
    /// How the shells show it (`file_preview`).
    pub viewer: Viewer,
}

/// A safe folder name for a course or term, matching the folders earlier
/// desktop releases created: every other UTF-16 unit becomes `_`, at most
/// 120 characters.
pub(crate) fn folder_name(value: &str) -> String {
    let mut name = String::new();
    for character in value.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-') {
            name.push(character);
        } else {
            name.extend(std::iter::repeat_n('_', character.len_utf16()));
        }
    }
    name.truncate(120);
    if name.is_empty() || name == "." || name == ".." {
        "course".into()
    } else {
        name
    }
}

pub fn component(value: &str) -> Result<&str, StorageError> {
    if value.is_empty()
        || value.len() > 120
        || value == "."
        || value == ".."
        || !value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
    {
        return Err(StorageError::Input(
            "Invalid course folder component".into(),
        ));
    }
    Ok(value)
}

pub(crate) fn storage_dir(root: &Path, parts: &[&str]) -> Result<PathBuf, StorageError> {
    fs::create_dir_all(root).map_err(storage_error)?;
    let canonical_root = canonical(root).map_err(storage_error)?;
    let mut path = canonical_root.clone();
    for name in parts {
        path.push(component(name)?);
        if path.exists() {
            let metadata = fs::symlink_metadata(&path).map_err(storage_error)?;
            if metadata.file_type().is_symlink()
                || !canonical(&path)
                    .map_err(storage_error)?
                    .starts_with(&canonical_root)
            {
                return Err(StorageError::Storage(
                    "Course folder points outside storage root".into(),
                ));
            }
        }
        fs::create_dir_all(&path).map_err(storage_error)?;
    }
    Ok(path)
}

pub(crate) fn describe(
    path: PathBuf,
    id: String,
    section: String,
    cached: bool,
    read_text: bool,
) -> Result<LocalFile, StorageError> {
    if fs::symlink_metadata(&path)
        .map_err(storage_error)?
        .file_type()
        .is_symlink()
    {
        return Err(StorageError::Storage("Cannot read symbolic link".into()));
    }
    let bytes = path.metadata().map_err(storage_error)?.len();
    let text = if read_text && bytes <= crate::file_preview::MAX_TEXT_BYTES {
        fs::read_to_string(&path).ok()
    } else {
        None
    };
    let name = if uuid::Uuid::parse_str(&id).is_ok() {
        let mut prefix = [0u8; 512];
        let size = fs::File::open(&path)
            .and_then(|mut file| file.read(&mut prefix))
            .unwrap_or(0);
        String::from_utf8_lossy(&prefix[..size])
            .lines()
            .next()
            .unwrap_or("Note")
            .trim_start_matches('#')
            .trim()
            .chars()
            .take(100)
            .collect()
    } else {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    // A note's name is its title; its kind is its file's.
    let viewer = crate::file_preview::viewer_of_file(
        &path,
        &path.file_name().unwrap_or_default().to_string_lossy(),
        None,
    );
    Ok(LocalFile {
        id,
        name,
        section,
        path: path.to_string_lossy().into(),
        bytes,
        cached,
        text,
        viewer,
    })
}

/// Validate a file selected from a material result before the shell opens it.
pub fn stored_file(root: &Path, raw_path: &str) -> Result<PathBuf, StorageError> {
    let supplied_root = root;
    let root = canonical(supplied_root).map_err(storage_error)?;
    let raw = plain(Path::new(raw_path));
    // macOS commonly reports the same temporary path as both `/tmp/...` and
    // `/private/tmp/...`. Derive components from either spelling, then walk
    // them below the canonical root so symlinks are still rejected.
    let relative = raw
        .strip_prefix(supplied_root)
        .or_else(|_| raw.strip_prefix(&root))
        .map_err(|_| outside_storage())?;
    let mut checked = root.clone();
    for component in relative.components() {
        let std::path::Component::Normal(component) = component else {
            return Err(outside_storage());
        };
        checked.push(component);
        if fs::symlink_metadata(&checked)
            .map_err(storage_error)?
            .file_type()
            .is_symlink()
        {
            return Err(outside_storage());
        }
    }
    let path = canonical(raw).map_err(storage_error)?;
    if !path.is_file() || !path.starts_with(root) {
        return Err(outside_storage());
    }
    Ok(path)
}

fn outside_storage() -> StorageError {
    StorageError::Storage("File is outside the course folder".into())
}

pub(crate) fn regular_file(path: &Path) -> Result<bool, StorageError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(StorageError::Storage("Cannot read symbolic link".into()))
        }
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(storage_error(error)),
    }
}

fn storage_error(error: impl std::fmt::Display + 'static) -> StorageError {
    if denied(&error) {
        StorageError::Denied(failure_text(error))
    } else {
        StorageError::Storage(error.to_string())
    }
}

/// What to do when the system refuses a write into the course folder. On
/// Windows that is usually Controlled folder access, which guards Documents
/// against apps it does not trust yet.
#[cfg(windows)]
pub(crate) const WRITE_DENIED: &str = "Windows blocked writing to the course folder. If Controlled folder access is on (Windows Security > Virus & threat protection > Ransomware protection), allow IsctCompanion there, or choose another course folder in Settings.";
#[cfg(not(windows))]
pub(crate) const WRITE_DENIED: &str = "The system blocked writing to the course folder. Check its permissions, or choose another course folder in Settings.";

/// Text for a failed course-folder operation, shared by notes, materials and
/// workspaces. A refused write says how to allow it.
pub(crate) fn failure_text(error: impl std::fmt::Display + 'static) -> String {
    if denied(&error) {
        format!("{WRITE_DENIED} ({error})")
    } else {
        error.to_string()
    }
}

pub(crate) fn denied(error: &(impl std::any::Any + 'static)) -> bool {
    (error as &dyn std::any::Any)
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied)
}

/// The one way Core replaces a small file (JSON state, a token, a note):
/// `contents` go to a 0600 temporary file beside `path`, which is synced,
/// renamed over `path` in one step and the folder synced, so a crash leaves
/// the old file or the new one, never a part. `rename` replaces an existing
/// file on every target (`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` on
/// Windows), so the old file is never moved aside first. A read-modify-write
/// stays serialized by the service that owns the file: a rename does not
/// prevent a lost update.
pub fn durable_replace(path: &Path, contents: &[u8]) -> Result<(), StorageError> {
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp).map_err(storage_error)?;
        file.write_all(contents).map_err(storage_error)?;
        file.sync_all().map_err(storage_error)?;
        drop(file);
        fs::rename(&temp, path).map_err(storage_error)?;
        if let Some(parent) = path.parent() {
            sync_directory(parent).map_err(storage_error)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

/// Makes a closed file's contents durable. Unix flushes through any handle,
/// and a file copied from a read-only source could not be opened to write.
#[cfg(unix)]
pub(crate) fn sync_file(path: &Path) -> std::io::Result<()> {
    fs::File::open(path)?.sync_all()
}

/// `FlushFileBuffers` needs a handle with write access: through a read-only
/// one it fails with ERROR_ACCESS_DENIED (os error 5).
#[cfg(windows)]
pub(crate) fn sync_file(path: &Path) -> std::io::Result<()> {
    fs::OpenOptions::new().write(true).open(path)?.sync_all()
}

/// Makes a folder's entries (a rename, a new file) durable.
#[cfg(unix)]
pub(crate) fn sync_directory(directory: &Path) -> std::io::Result<()> {
    fs::File::open(directory)?.sync_all()
}

/// NTFS journals its metadata, and `std` opens no directory handle a
/// flush could take, so a rename is as durable as the file system makes it.
#[cfg(windows)]
pub(crate) fn sync_directory(_directory: &Path) -> std::io::Result<()> {
    Ok(())
}
