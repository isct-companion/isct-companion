//! A file that lands only when complete: it is written under a temporary name
//! beside its target and renamed once whole, and an unfinished one is removed.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use tokio::{
    fs::{File, OpenOptions},
    io::AsyncWriteExt,
};

/// The partial files of one writer, numbered so that no two share a name.
pub struct PartialFiles {
    sequence: AtomicU64,
}

impl Default for PartialFiles {
    fn default() -> Self {
        Self {
            sequence: AtomicU64::new(1),
        }
    }
}

impl PartialFiles {
    /// A new file beside `target`, named for this process
    /// (`app_rules::files::names::partial_download_owner` reads the name).
    pub async fn create(&self, target: &Path) -> std::io::Result<(File, TempPath)> {
        let base = target
            .file_name()
            .map(|name| name.to_os_string())
            .unwrap_or_else(|| OsString::from("download"));
        for _ in 0..16 {
            let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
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
                Err(error) => return Err(error),
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    }
}

/// Waits until what was written is in the file and on disk, before the file
/// is renamed into place and its waiters are told. A tokio `File` answers a
/// write once the bytes are handed to a blocking thread, so without this a
/// caller could read the finished file before they land.
pub async fn finish(mut file: File) -> std::io::Result<()> {
    file.flush().await?;
    file.sync_all().await
}

/// Where a partial file is, removed when dropped unless the file landed.
pub struct TempPath {
    path: PathBuf,
    armed: bool,
}

impl TempPath {
    /// Moves the finished file to `target`, replacing a file there.
    pub async fn rename_to(mut self, target: &Path) -> std::io::Result<()> {
        tokio::fs::rename(&self.path, target).await?;
        self.disarm();
        Ok(())
    }

    /// Moves the finished file to the first free name in `directory`, `name`
    /// or a numbered one, and answers its path and name; `None` when all are
    /// taken. The name is taken by creating its file (`create_new`), so two
    /// files of one name that finish together get two names; the rename then
    /// replaces that empty file.
    pub async fn take_free_name(
        mut self,
        directory: &Path,
        name: &str,
    ) -> std::io::Result<Option<(PathBuf, String)>> {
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
                Err(error) => return Err(error),
            }
            if let Err(error) = tokio::fs::rename(&self.path, &path).await {
                let _ = tokio::fs::remove_file(&path).await;
                return Err(error);
            }
            self.disarm();
            return Ok(Some((path, candidate)));
        }
        Ok(None)
    }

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
