//! The folder the person's course files are kept in on this device, and the
//! services that work in it: notes, downloaded materials and their cleanup
//! (`approach/course-files-root-split`). A shell names the platform's own
//! folder once at start; the person's choice is a file of the data folder, so
//! every entry to Core finds the same one.
use crate::{
    contracts::course_file_policy,
    course_materials::{CourseMaterials, MaterialError},
    data::DataStore,
    downloads::Downloader,
    notes::{NoteStore, Notes},
    storage::{durable_replace, StorageError},
};
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

const CHOICE: &str = "course-files-root.json";

/// The desktop's own folder in the person's documents, and the development
/// app's.
pub const FOLDER: &str = "IsctCompanion";
pub const DEV_FOLDER: &str = "IsctCompanion Dev";

#[derive(Clone)]
pub struct CourseFiles {
    pub(crate) store: DataStore,
    notes: NoteStore,
    downloads: Downloader,
    /// The platform's own folder, as the shell named it.
    own: Arc<OnceLock<PathBuf>>,
}

/// Where course files are kept now.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CourseFolderInfo {
    pub root: PathBuf,
    pub custom: bool,
}

impl CourseFiles {
    pub(crate) fn new(store: DataStore, downloads: Downloader) -> Self {
        Self {
            store,
            notes: NoteStore::default(),
            downloads,
            own: Arc::default(),
        }
    }

    /// Opens the folder the person picked, else `own`, the platform's. Only a
    /// missing choice means the platform's: any other read failure is an
    /// error, because the folder opened first holds for the process.
    pub fn start(&self, own: PathBuf) -> Result<(), StorageError> {
        let picked = self.picked()?;
        let own = self.own.get_or_init(|| own).clone();
        self.notes.at(picked.unwrap_or(own));
        Ok(())
    }

    fn choice(&self) -> PathBuf {
        self.store.paths().root().join(CHOICE)
    }

    fn picked(&self) -> Result<Option<PathBuf>, StorageError> {
        let unreadable = |error: String| {
            StorageError::Storage(format!("course storage settings are unreadable: {error}"))
        };
        match fs::read_to_string(self.choice()) {
            // Releases before `storage::canonical` saved a `\\?\` path on Windows.
            Ok(raw) => serde_json::from_str::<PathBuf>(&raw)
                .map(|path| Some(crate::storage::plain(&path).to_path_buf()))
                .map_err(|error| unreadable(error.to_string())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(unreadable(error.to_string())),
        }
    }

    pub fn root(&self) -> Result<PathBuf, StorageError> {
        self.notes
            .selected_root()
            .ok_or_else(|| StorageError::Storage("Course storage is not selected yet".into()))
    }

    pub fn info(&self) -> Result<CourseFolderInfo, StorageError> {
        Ok(CourseFolderInfo {
            root: self.root()?,
            custom: self.picked()?.is_some(),
        })
    }

    /// Keeps course files in `folder` from now on, or in the platform's own
    /// again. Files already saved stay where they are.
    pub fn choose(&self, folder: Option<&Path>) -> Result<CourseFolderInfo, StorageError> {
        let failed = StorageError::Storage;
        let choice = self.choice();
        let root = match folder {
            Some(folder) => {
                crate::storage::canonical(folder).map_err(|error| failed(error.to_string()))?
            }
            None => self
                .own
                .get()
                .cloned()
                .ok_or_else(|| failed("Course storage is not selected yet".into()))?,
        };
        let record = folder
            .is_some()
            .then(|| serde_json::to_vec(&root))
            .transpose()
            .map_err(|error| failed(error.to_string()))?;
        self.notes
            .select_root(root.clone(), || match &record {
                Some(record) => durable_replace(&choice, record),
                None => match fs::remove_file(&choice) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => {
                        Err(failed(error.to_string()))
                    }
                    _ => Ok(()),
                },
            })
            .map_err(|error| failed(error.to_string()))?;
        Ok(CourseFolderInfo {
            root,
            custom: folder.is_some(),
        })
    }

    pub fn notes(&self) -> Result<Notes, StorageError> {
        Ok(self.notes.at(self.root()?))
    }

    pub fn materials(&self) -> Result<CourseMaterials, StorageError> {
        Ok(self.materials_at(self.root()?))
    }

    pub(crate) fn materials_at(&self, root: PathBuf) -> CourseMaterials {
        CourseMaterials::new(self.store.clone(), root, self.downloads.clone())
    }

    /// Removes the downloaded files nobody opened for as long as the person's
    /// setting keeps them, and partial downloads another process left. Nothing
    /// to do before a shell named a folder.
    pub(crate) fn clean(&self) -> Result<usize, MaterialError> {
        let Ok(root) = self.root() else {
            return Ok(0);
        };
        let policy = course_file_policy().retention_days;
        let days = self
            .store
            .device_preference("/autoCleanDays")
            .ok()
            .flatten()
            .as_ref()
            .and_then(Value::as_u64)
            .map_or(u64::from(policy.default), |days| {
                days.clamp(policy.min.into(), policy.max.into())
            });
        crate::course_materials::clean_materials(&root, days)
    }
}

#[cfg(test)]
#[path = "tests/course_files.rs"]
mod tests;
