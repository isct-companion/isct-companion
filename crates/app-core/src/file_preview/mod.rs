//! Downloaded files as they lie on disk: which viewer shows one, told by its
//! first bytes where its name does not say (`app_rules::files::viewer`
//! decides), and the files inside a ZIP.

pub mod archive;

pub(crate) use app_infra::files::viewer_of_file;
pub use app_rules::files::viewer::*;
