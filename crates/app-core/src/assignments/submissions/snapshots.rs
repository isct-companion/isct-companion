//! The snapshots LMS writes upload, by sha256
//! (`approach/snapshot-reference-publication`).
//!
//! A capture copies `submit/` into a private `staging/<boot>/<capture>/`,
//! hashing the bytes as they are copied, and syncs them; nothing else looks
//! there. [`Snapshots::publish`] then holds the publication lock while it
//! places each object and runs the caller's ledger transaction that records
//! the references: an object already there and intact is reused, a missing
//! or damaged one is replaced by the complete staged file in one rename
//! (never deleted first), and the folder is synced before the references
//! commit. A crash in between leaves objects nobody names, never a name
//! without its object. Collection runs in maintenance only, under the same
//! lock, after the references it drops have committed.
use super::{preparation::SnapshotFile, Preparation, SubmissionError};
use app_infra::files;
use app_local::{files::workspaces::HandInError, store::StoreRoot};
use app_school::moodle::submission::UploadFile;
use sha2::{Digest as _, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

const OBJECTS: &str = "objects";
const STAGING: &str = "staging";

pub(super) struct Snapshots {
    objects: PathBuf,
    staging: PathBuf,
    /// This run's staging folder; other runs' are left by crashes.
    boot: String,
    publication: Mutex<()>,
    /// A publication on a blocking thread may outlive its caller; the
    /// data folder stays this process's until it ends.
    _root: Arc<StoreRoot>,
}

/// One capture's staged copies; its folder goes when it is dropped.
pub(super) struct Capture {
    folder: PathBuf,
    staged: Vec<Staged>,
}

struct Staged {
    file: SnapshotFile,
    path: PathBuf,
}

impl Capture {
    pub(super) fn files(&self) -> Vec<SnapshotFile> {
        self.staged.iter().map(|copy| copy.file.clone()).collect()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Snapshots {
    pub(super) fn open(generation: &Path, root: Arc<StoreRoot>) -> Result<Self, SubmissionError> {
        Self::create_folders(generation)?;
        Ok(Self {
            objects: generation.join(OBJECTS),
            staging: generation.join(STAGING),
            boot: root.boot().to_owned(),
            publication: Mutex::new(()),
            _root: root,
        })
    }

    pub(super) fn create_folders(generation: &Path) -> Result<(), SubmissionError> {
        fs::create_dir_all(generation.join(OBJECTS))?;
        fs::create_dir_all(generation.join(STAGING))?;
        Ok(())
    }

    /// Copies the regular files `names` of `submit` into a new staging
    /// folder, hashing the bytes as they are copied, so the digest is that
    /// of what is kept, whatever happens to `submit/` meanwhile. By name.
    pub(super) fn capture(
        &self,
        submit: &Path,
        names: &[String],
    ) -> Result<Capture, SubmissionError> {
        if names.is_empty() {
            return Err(HandInError::Empty.into());
        }
        let folder = self
            .staging
            .join(&self.boot)
            .join(uuid::Uuid::now_v7().to_string());
        fs::create_dir_all(&folder)?;
        let mut capture = Capture { folder, staged: Vec::new() };
        for (index, name) in names.iter().enumerate() {
            let source = submit.join(name);
            let kind = fs::symlink_metadata(&source)?;
            if kind.is_dir() {
                return Err(HandInError::NeedsZip.into());
            }
            if !kind.is_file() {
                return Err(HandInError::FilesOnly.into());
            }
            let path = capture.folder.join(index.to_string());
            let Digest { sha256, bytes } = copy_hashed(&source, &path)?;
            let file = SnapshotFile {
                name: name.clone(),
                bytes,
                sha256,
            };
            capture.staged.push(Staged { file, path });
        }
        files::sync_directory(&capture.folder)?;
        capture.staged.sort_by(|a, b| a.file.name.cmp(&b.file.name));
        Ok(capture)
    }

    /// Places the capture's objects, then runs `commit`, the ledger
    /// transaction that records the references to them, all under the
    /// publication lock.
    pub(super) fn publish(
        &self,
        capture: Option<Capture>,
        commit: impl FnOnce() -> Result<Preparation, SubmissionError>,
    ) -> Result<Preparation, SubmissionError> {
        let _publication = self
            .publication
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(capture) = &capture {
            for copy in &capture.staged {
                // A damaged object under this name is replaced whole.
                if !self.holds(&copy.file) {
                    fs::rename(&copy.path, self.object(&copy.file))?;
                }
            }
            files::sync_directory(&self.objects)?;
        }
        commit()
    }

    /// Whether every file's object is still there with its size and digest.
    pub(super) fn intact(&self, files: &[SnapshotFile]) -> bool {
        files.iter().all(|file| self.holds(file))
    }

    fn holds(&self, file: &SnapshotFile) -> bool {
        digest_of(&self.object(file))
            .is_ok_and(|kept| kept.sha256 == file.sha256 && kept.bytes == file.bytes)
    }

    fn object(&self, file: &SnapshotFile) -> PathBuf {
        self.objects.join(&file.sha256)
    }

    /// The snapshot files as the transport uploads them.
    pub(super) fn uploads(&self, files: &[SnapshotFile]) -> Vec<UploadFile> {
        files
            .iter()
            .map(|file| UploadFile {
                name: file.name.clone(),
                path: self.object(file),
                bytes: file.bytes,
            })
            .collect()
    }

    /// Maintenance: `expire` commits the ledger's dropped references, then
    /// every object no reference names and the staging folders of earlier
    /// runs go, all under the publication lock. Returns how many objects
    /// went.
    pub(super) fn collect(
        &self,
        expire: impl FnOnce() -> Result<BTreeSet<String>, SubmissionError>,
    ) -> Result<usize, SubmissionError> {
        let _publication = self
            .publication
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let referenced = expire()?;
        let mut removed = 0;
        for entry in fs::read_dir(&self.objects)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !referenced.contains(&name) && fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
        for entry in fs::read_dir(&self.staging)?.flatten() {
            if entry.file_name().to_string_lossy() != self.boot.as_str() {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Ok(removed)
    }
}

/// A file's content: its sha256 and size.
struct Digest {
    sha256: String,
    bytes: u64,
}

/// Copies `source` to a new file `target`, synced, and returns the copied
/// bytes' digest.
fn copy_hashed(source: &Path, target: &Path) -> io::Result<Digest> {
    let input = fs::File::open(source)?;
    let mut options = fs::OpenOptions::new();
    let mut output = options.create_new(true).write(true).open(target)?;
    let digest = hash_through(input, &mut output)?;
    output.sync_all()?;
    Ok(digest)
}

fn digest_of(path: &Path) -> io::Result<Digest> {
    hash_through(fs::File::open(path)?, &mut io::sink())
}

/// Hashes the bytes as they pass from `input` to `output`.
fn hash_through(mut input: impl Read, output: &mut impl Write) -> io::Result<Digest> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut bytes = 0_u64;
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        output.write_all(&buffer[..read])?;
        bytes += read as u64;
    }
    Ok(Digest {
        sha256: data_encoding::HEXLOWER.encode(&hasher.finalize()),
        bytes,
    })
}
