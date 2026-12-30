//! Canonicalize paths, read file headers and make writes durable without choosing a storage layout.

pub mod partial;

use app_rules::files::viewer::{viewer, Viewer};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// How much of a file is read to tell text from binary.
const SNIFF_BYTES: usize = 1024;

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

/// What a failed file operation says, wherever the file is. A refusal says what
/// to do about it; the course folder has words of its own
/// (`app_rules::files::COURSE_FOLDER_DENIED`).
pub fn failure_text(error: &std::io::Error) -> String {
    #[cfg(windows)]
    const DENIED: &str = "Windows refused access to this file. If Controlled folder access is on (Windows Security > Virus & threat protection > Ransomware protection), allow IsctCompanion there, or check the folder's permissions.";
    #[cfg(not(windows))]
    const DENIED: &str =
        "The system refused access to this file. Check the permissions of its folder.";
    if error.kind() == std::io::ErrorKind::PermissionDenied {
        format!("{DENIED} ({error})")
    } else {
        error.to_string()
    }
}

/// The one way Core replaces a small file (JSON state, a token, a note):
/// `contents` go to a 0600 temporary file beside `path`, which is synced,
/// renamed over `path` in one step and the folder synced, so a crash leaves
/// the old file or the new one, never a part. `rename` replaces an existing
/// file on every target (`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` on
/// Windows), so the old file is never moved aside first. A read-modify-write
/// stays serialized by the service that owns the file: a rename does not
/// prevent a lost update.
pub fn durable_replace(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = write_new(&temp, contents).and_then(|()| {
        fs::rename(&temp, path)?;
        path.parent().map_or(Ok(()), sync_directory)
    });
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

/// Writes and syncs a file nothing else has, which only the person may read.
fn write_new(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()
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

#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::unwrap_used)] // Shared test directories for dependent crates.
#[path = "../tests/folders.rs"]
pub mod test_support;

#[cfg(all(test, unix))]
#[path = "../tests/files.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/viewer.rs"]
mod viewer_tests;
