//! The person's course files: the folder, what a course item opens as, the
//! notes beside it, and how a file is named and described.

pub use crate::course_files::materials::{CourseMaterials, Material, MaterialFailure};
pub use app_infra::files::StorageError;
pub use app_local::files::{
    course_files::{CourseFolderInfo, DEV_FOLDER, FOLDER},
    materials::MaterialError,
    notes::{CourseFolder, NoteError, Notes},
    storage::{stored_file, LocalFile},
};
pub use app_rules::files::names::{name_candidates, safe_name};
