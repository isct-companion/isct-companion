//! What tests in several files need: a folder, an empty data store and a
//! vault. A fake one file needs stays in that file.

use crate::data::DataStore;
pub(crate) use app_infra::files::test_support::{folder, made_folder};
pub(crate) use app_infra::vault::test_support::{MemoryVault, NoVault};

#[cfg(feature = "desktop-workspaces")]
pub(crate) fn course_files(store: &DataStore) -> crate::course_files::CourseFiles {
    let files = crate::course_files::CourseFiles::new(store.clone(), Default::default());
    files.start(store.paths().root().join("files")).unwrap();
    files
}

/// An empty data store in a folder of its own.
pub(crate) fn data(name: &str) -> DataStore {
    DataStore::initialize_dir(folder(name)).unwrap().0
}
