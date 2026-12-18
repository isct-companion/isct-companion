//! Local course materials and notes. No file bytes or session cookies reach JS;
//! CourseMaterials in Core owns material downloads and cache policy.
use crate::data::DataStore;
use crate::{failed, CommandError};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

use app_core::course_materials::CourseMaterials;
pub(crate) use app_core::course_materials::Material;
use app_core::error_code::ErrorCode;
pub(crate) use app_core::notes::CourseFolder;
use app_core::notes::Notes;
use app_core::storage;
pub(crate) use app_core::storage::LocalFile;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StorageInfo {
    root: String,
    custom: bool,
    can_choose: bool,
}
/// The folder course files are kept in now (Core's `CourseFiles`).
pub(crate) fn root(app: &AppHandle) -> Result<PathBuf, CommandError> {
    crate::core_ports::core(app)
        .course_files
        .root()
        .map_err(CommandError::from)
}
/// The demo scene's course files stay inside its own data folder, out of
/// Documents, and go when that folder does.
#[cfg(feature = "demo")]
pub(crate) fn default_root(app: &AppHandle) -> Result<PathBuf, CommandError> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(failed(ErrorCode::Storage))?
        .join("Courses"))
}

#[cfg(not(feature = "demo"))]
pub(crate) fn default_root(app: &AppHandle) -> Result<PathBuf, CommandError> {
    let base = app
        .path()
        .document_dir()
        .or_else(|_| app.path().app_data_dir())
        .map_err(failed(ErrorCode::Storage))?;
    // A development build (`isolated_dev`) keeps its own course folder.
    Ok(base.join(if cfg!(isolated_dev) {
        app_core::course_files::DEV_FOLDER
    } else {
        app_core::course_files::FOLDER
    }))
}

/// Keep canonical/extended paths internally, but never expose Windows' `\\?\`
/// prefix or locale-dependent backslashes in user-facing text.
pub(crate) fn display_root(path: &Path) -> String {
    let value = path.to_string_lossy();
    #[cfg(windows)]
    {
        let value = value
            .strip_prefix(r"\\?\UNC\")
            .map(|rest| format!(r"\\{rest}"))
            .or_else(|| value.strip_prefix(r"\\?\").map(str::to_string))
            .unwrap_or_else(|| value.into_owned());
        value.replace('\u{5c}', "/")
    }
    #[cfg(not(windows))]
    value.into_owned()
}
pub(crate) fn materials(app: &AppHandle) -> Result<CourseMaterials, CommandError> {
    crate::core_ports::core(app)
        .course_files
        .materials()
        .map_err(CommandError::from)
}
pub(crate) fn notes(app: &AppHandle) -> Result<Notes, CommandError> {
    crate::core_ports::core(app)
        .course_files
        .notes()
        .map_err(CommandError::from)
}

#[tauri::command]
pub(crate) async fn course_storage_info(
    webview: tauri::Webview,
    app: AppHandle,
) -> Result<StorageInfo, CommandError> {
    crate::require_local_main(&webview)?;
    let info = crate::core_ports::core(&app).course_files.info()?;
    Ok(StorageInfo {
        root: display_root(&info.root),
        custom: info.custom,
        can_choose: true,
    })
}
#[tauri::command]
pub(crate) async fn choose_course_storage(
    webview: tauri::Webview,
    app: AppHandle,
    reset: bool,
) -> Result<StorageInfo, CommandError> {
    crate::require_local_main(&webview)?;
    let chosen = if reset {
        None
    } else {
        let Some(chosen) =
            crate::native_dialog::pick_folder(&webview.window(), "Course materials and notes")
                .await?
        else {
            return course_storage_info(webview, app).await;
        };
        Some(chosen)
    };
    let files = crate::core_ports::core(&app).course_files.clone();
    tauri::async_runtime::spawn_blocking(move || files.choose(chosen.as_deref()))
        .await
        .map_err(CommandError::join)??;
    course_storage_info(webview, app).await
}
async fn run_note_mutation<T: Send + 'static>(
    app: &AppHandle,
    mutate: impl FnOnce(Notes, DataStore) -> Result<T, app_core::notes::NoteError> + Send + 'static,
) -> Result<T, CommandError> {
    let service = notes(app)?;
    let data = crate::core_ports::core(app).store.clone();
    crate::core_ports::runtime(app)
        .run(async move {
            tauri::async_runtime::spawn_blocking(move || {
                mutate(service, data).map_err(CommandError::from)
            })
            .await
            .map_err(CommandError::join)?
        })
        .await?
}

#[tauri::command]
pub(crate) async fn save_course_note(
    webview: tauri::Webview,
    app: AppHandle,
    context: CourseFolder,
    id: String,
    text: String,
) -> Result<LocalFile, CommandError> {
    crate::require_local_main(&webview)?;
    run_note_mutation(&app, move |service, data| {
        service.save(&data, context, id, text)
    })
    .await
}
#[tauri::command]
pub(crate) async fn read_course_note(
    webview: tauri::Webview,
    app: AppHandle,
    context: CourseFolder,
    id: String,
) -> Result<LocalFile, CommandError> {
    crate::require_local_main(&webview)?;
    let service = notes(&app)?;
    let data = crate::core_ports::core(&app).store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        service.read(&data, context, id).map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::join)?
}
#[tauri::command]
pub(crate) async fn move_course_note(
    webview: tauri::Webview,
    app: AppHandle,
    context: CourseFolder,
    id: String,
    restore: bool,
) -> Result<bool, CommandError> {
    crate::require_local_main(&webview)?;
    run_note_mutation(&app, move |service, data| {
        service.move_note(&data, context, id, restore)
    })
    .await
}
#[tauri::command]
pub(crate) async fn list_course_notes(
    webview: tauri::Webview,
    app: AppHandle,
    course_id: String,
    sections: Vec<String>,
) -> Result<Vec<LocalFile>, CommandError> {
    crate::require_local_main(&webview)?;
    let service = notes(&app)?;
    let data = crate::core_ports::core(&app).store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        service
            .list(&data, &course_id, sections)
            .map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::join)?
}
/// What `url` opens as for the course `course_id` (Core's `Material`): a
/// course file from disk, downloaded first when asked; files over `limit`
/// bytes are reported instead of downloaded.
#[tauri::command]
pub(crate) async fn open_material(
    webview: tauri::Webview,
    app: AppHandle,
    course_id: String,
    url: String,
    download: bool,
    read_text: bool,
    limit: Option<u64>,
) -> Result<Material, CommandError> {
    crate::require_local_main(&webview)?;
    let materials = materials(&app)?;
    let result = crate::core_ports::runtime(&app)
        .run(async move {
            materials
                .open(course_id, url, download, read_text, limit)
                .await
        })
        .await??;
    if let Material::Ready { file, .. } = &result {
        app.asset_protocol_scope()
            .allow_file(&file.path)
            .map_err(failed(ErrorCode::Storage))?;
    }
    Ok(result)
}

/// A path the app saved under the storage root; anything else is refused.
pub(crate) fn stored_file(app: &AppHandle, path: &str) -> Result<PathBuf, CommandError> {
    storage::stored_file(&root(app)?, path).map_err(CommandError::from)
}
#[tauri::command]
pub(crate) async fn open_course_file(
    webview: tauri::Webview,
    app: AppHandle,
    path: String,
    reveal: bool,
) -> Result<(), CommandError> {
    crate::require_local_main(&webview)?;
    let path = stored_file(&app, &path)?;
    crate::downloads::show_file(&app, &path, reveal)
}
#[cfg(all(test, windows))]
#[path = "tests/lms_files.rs"]
mod tests;
