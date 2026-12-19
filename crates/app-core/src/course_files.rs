//! Binds the selected local course folder to Core's downloader.
use crate::{course_materials::CourseMaterials, downloads::Downloader};
pub use app_local::files::course_files::{CourseFolderInfo, DEV_FOLDER, FOLDER};
use app_local::{
    files::{course_files::CourseFiles as LocalFiles, storage::StorageError},
    store::DataStore,
};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct CourseFiles {
    local: LocalFiles,
    downloads: Downloader,
}

impl CourseFiles {
    pub fn start(&self, own: PathBuf) -> Result<(), StorageError> {
        self.local.start(own)
    }

    pub fn root(&self) -> Result<PathBuf, StorageError> {
        self.local.root()
    }

    pub fn info(&self) -> Result<CourseFolderInfo, StorageError> {
        self.local.info()
    }

    pub fn choose(&self, folder: Option<&Path>) -> Result<CourseFolderInfo, StorageError> {
        self.local.choose(folder)
    }

    #[cfg(any(feature = "operations", feature = "desktop-workspaces"))]
    pub(crate) fn store(&self) -> &DataStore {
        &self.local.store
    }

    pub fn notes(&self) -> Result<app_local::files::notes::Notes, StorageError> {
        self.local.notes()
    }

    pub fn clean(&self) -> Result<usize, app_local::files::materials::MaterialError> {
        self.local.clean()
    }

    pub(crate) fn new(store: DataStore, downloads: Downloader) -> Self {
        Self {
            local: LocalFiles::new(store),
            downloads,
        }
    }

    pub fn materials(&self) -> Result<CourseMaterials, StorageError> {
        Ok(self.materials_at(self.root()?))
    }

    pub(crate) fn materials_at(&self, root: PathBuf) -> CourseMaterials {
        CourseMaterials::new(self.local.store.clone(), root, self.downloads.clone())
    }
}
