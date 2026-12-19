//! Canonicalize paths, read file headers and make writes durable without choosing a storage layout.

use app_rules::error::{Coded, ErrorCode};
use app_rules::files::viewer::{viewer, Viewer};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// The real path of `path`. Every root check and every path Core hands out
/// goes through here, so the two keep one spelling. On Windows that is the
/// plain `C:\…` one wherever it names the same file (`dunce`): the `\\?\`
/// form `fs::canonicalize` gives does not open in Explorer or most programs.
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    #[cfg(windows)]
    return dunce::canonicalize(path);
    #[cfg(not(windows))]
    path.canonicalize()
}

/// A path a shell gave back, in the spelling `canonical` gives: releases
/// before it handed out `\\?\` paths on Windows.
pub fn plain(path: &Path) -> &Path {
    #[cfg(windows)]
    return dunce::simplified(path);
    #[cfg(not(windows))]
    path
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

impl Coded for StorageError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Input(_) => ErrorCode::InvalidInput,
            Self::Storage(_) => ErrorCode::Storage,
            Self::Denied(_) => ErrorCode::WriteDenied,
        }
    }
}

pub fn storage_error(error: impl std::fmt::Display + 'static) -> StorageError {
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
pub const WRITE_DENIED: &str = "Windows blocked writing to the course folder. If Controlled folder access is on (Windows Security > Virus & threat protection > Ransomware protection), allow IsctCompanion there, or choose another course folder in Settings.";
#[cfg(not(windows))]
pub const WRITE_DENIED: &str = "The system blocked writing to the course folder. Check its permissions, or choose another course folder in Settings.";

/// Text for a failed course-folder operation, shared by notes, materials and
/// workspaces. A refused write says how to allow it.
pub fn failure_text(error: impl std::fmt::Display + 'static) -> String {
    if denied(&error) {
        format!("{WRITE_DENIED} ({error})")
    } else {
        error.to_string()
    }
}

pub fn denied(error: &(impl std::any::Any + 'static)) -> bool {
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
pub fn sync_file(path: &Path) -> std::io::Result<()> {
    fs::File::open(path)?.sync_all()
}

/// `FlushFileBuffers` needs a handle with write access: through a read-only
/// one it fails with ERROR_ACCESS_DENIED (os error 5).
#[cfg(windows)]
pub fn sync_file(path: &Path) -> std::io::Result<()> {
    fs::OpenOptions::new().write(true).open(path)?.sync_all()
}

/// Makes a folder's entries (a rename, a new file) durable.
#[cfg(unix)]
pub fn sync_directory(directory: &Path) -> std::io::Result<()> {
    fs::File::open(directory)?.sync_all()
}

/// NTFS journals its metadata, and `std` opens no directory handle a
/// flush could take, so a rename is as durable as the file system makes it.
#[cfg(windows)]
pub fn sync_directory(_directory: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::unwrap_used)] // Shared test directories for dependent crates.
#[path = "tests/folders.rs"]
pub mod test_support;

/// How much of a file is read to tell text from binary.
const SNIFF_BYTES: usize = 1024;

/// [`viewer`] of the file at `path`, reading its first bytes; a file that
/// cannot be read opens in another app.
pub fn viewer_of_file(path: &Path, name: &str, mime: Option<&str>) -> Viewer {
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    let bytes = fs::File::open(path)
        .and_then(|file| {
            let bytes = file.metadata()?.len();
            file.take(SNIFF_BYTES as u64).read_to_end(&mut head)?;
            Ok(bytes)
        })
        .ok();
    match bytes {
        Some(bytes) => viewer(name, mime, bytes, &head),
        None => Viewer::External,
    }
}

#[cfg(test)]
#[path = "tests/viewer.rs"]
mod viewer_tests;
