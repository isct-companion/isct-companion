//! Binds the selected local course folder to Core's downloader.
use crate::{course_materials::CourseMaterials, downloads::Downloader};
pub use app_local::files::course_files::{CourseFolderInfo, DEV_FOLDER, FOLDER};
use app_local::{
    files::{course_files::CourseFiles as LocalFiles, storage::StorageError},
    store::DataStore,
};
use std::path::PathBuf;

#[derive(Clone)]
pub struct CourseFiles {
    local: LocalFiles,
    downloads: Downloader,
}

impl std::ops::Deref for CourseFiles {
    type Target = LocalFiles;

    fn deref(&self) -> &LocalFiles {
        &self.local
    }
}

impl CourseFiles {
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
        CourseMaterials::new(self.store.clone(), root, self.downloads.clone())
    }
}
