//! Course storage path primitives shared by notes, materials and assignment
//! workspaces: safe folder components, canonical-root checks, file
//! descriptions and atomic writes. Download policy is `app-core`'s.
//!
//! A course-files root holds two trees, so each can be opened, cleaned or
//! handed to an editor on its own:
//!
//! ```text
//! <root>/material/<term>/<course>/materials/…            downloads, cleanable
//! <root>/material/<term>/<course>/<section>/notes/…      notes, never cleaned
//! <root>/workspace/<term>/<course>/<assignment>/…        assignment workspaces
//! ```

use app_infra::files::canonical;
use app_infra::files::plain;
use app_rules::error::{Coded, ErrorCode};
use app_rules::files::viewer::Viewer;
use app_rules::files::COURSE_FOLDER_DENIED;
use serde::Serialize;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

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

impl Coded for StorageError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Input(_) => ErrorCode::InvalidInput,
            Self::Storage(_) => ErrorCode::Storage,
            Self::Denied(_) => ErrorCode::WriteDenied,
        }
    }
}

impl From<io::Error> for StorageError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::PermissionDenied {
            Self::Denied(format!("{COURSE_FOLDER_DENIED} ({error})"))
        } else {
            Self::Storage(error.to_string())
        }
    }
}

/// Enumerate only real child directories. A partial listing cannot establish
/// whether a workspace exists or which files a cleanup may remove.
pub(super) fn child_directories(path: &Path) -> io::Result<Vec<PathBuf>> {
    let mut directories = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            directories.push(entry.path());
        }
    }
    Ok(directories)
}

/// Downloaded materials, with the notes beside them.
pub(crate) const MATERIAL_TREE: &str = "material";
#[cfg(feature = "desktop-workspaces")]
pub(crate) const WORKSPACE_TREE: &str = "workspace";

/// `<root>/material`.
pub(crate) fn material_root(root: &Path) -> PathBuf {
    root.join(MATERIAL_TREE)
}

/// `<root>/workspace`.
#[cfg(feature = "desktop-workspaces")]
pub(crate) fn workspace_root(root: &Path) -> PathBuf {
    root.join(WORKSPACE_TREE)
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LocalFile {
    pub id: String,
    pub name: String,
    pub section: String,
    pub path: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub cached: bool,
    pub text: Option<String>,
    /// How the shells show it (`file_preview`).
    pub viewer: Viewer,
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
        return Err(StorageError::Input("Invalid course folder component".into()));
    }
    Ok(value)
}

pub(super) fn storage_dir(root: &Path, parts: &[&str]) -> Result<PathBuf, StorageError> {
    fs::create_dir_all(root)?;
    let canonical_root = canonical(root)?;
    let mut path = canonical_root.clone();
    for name in parts {
        path.push(component(name)?);
        if path.try_exists()? {
            let metadata = fs::symlink_metadata(&path)?;
            if metadata.file_type().is_symlink() || !canonical(&path)?.starts_with(&canonical_root)
            {
                return Err(StorageError::Storage(
                    "Course folder points outside storage root".into(),
                ));
            }
        }
        fs::create_dir_all(&path)?;
    }
    Ok(path)
}

pub fn describe(
    path: PathBuf,
    id: String,
    section: String,
    cached: bool,
    read_text: bool,
) -> Result<LocalFile, StorageError> {
    if fs::symlink_metadata(&path)?.file_type().is_symlink() {
        return Err(StorageError::Storage("Cannot read symbolic link".into()));
    }
    let bytes = path.metadata()?.len();
    let text = if read_text && bytes <= app_rules::files::viewer::MAX_TEXT_BYTES {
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
    let viewer = app_infra::files::viewer_of_file(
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
    let root = canonical(supplied_root)?;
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
        if fs::symlink_metadata(&checked)?.file_type().is_symlink() {
            return Err(outside_storage());
        }
    }
    let path = canonical(raw)?;
    if !path.is_file() || !path.starts_with(root) {
        return Err(outside_storage());
    }
    Ok(path)
}

fn outside_storage() -> StorageError {
    StorageError::Storage("File is outside the course folder".into())
}

pub fn regular_file(path: &Path) -> Result<bool, StorageError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(StorageError::Storage("Cannot read symbolic link".into()))
        }
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}
