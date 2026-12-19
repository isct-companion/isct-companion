//! Shared store and vault fixtures plus Core's downloader wiring.
pub(crate) use app_infra::vault::test_support::MemoryVault;
#[cfg(any(feature = "agent", all(feature = "campus-printer", windows)))]
pub(crate) use app_infra::vault::test_support::NoVault;
#[cfg(feature = "desktop-workspaces")]
use app_local::store::DataStore;
pub(crate) use app_local::test_support::{data, folder, made_folder};
#[cfg(feature = "desktop-workspaces")]
pub(crate) fn course_files(store: &DataStore) -> crate::course_files::CourseFiles {
    let files = crate::course_files::CourseFiles::new(store.clone(), Default::default());
    files.start(store.paths().root().join("files")).unwrap();
    files
}
