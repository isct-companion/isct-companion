//! Backup command adapters and saving exported files.
use crate::{cloud_sync, require_local_main};
use crate::{failed, CommandError};
use app_core::{
    error::ErrorCode,
    store::{parse_import, BackupService, DataStore},
};
use tauri::Manager;

pub(crate) fn service(app: &tauri::AppHandle) -> BackupService {
    BackupService::new(app.state::<DataStore>().inner().clone())
}

#[tauri::command]
pub(crate) async fn export_backup(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<String, CommandError> {
    require_local_main(&webview)?;
    let backup = service(&app);
    // A slow notes volume must not hold the workspace database command gate.
    tauri::async_runtime::spawn_blocking(move || backup.export().map_err(CommandError::from))
        .await
        .map_err(CommandError::join)?
}

/// Saves a file the person exported (calendar, backup) where they choose.
/// The main webview has no `on_download` handler, so WebKit cancels
/// `<a download>` clicks there. Resolves false when the dialog is cancelled.
#[tauri::command]
pub(crate) async fn save_file(
    webview: tauri::Webview,
    name: String,
    contents: String,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    if name.trim().is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(CommandError::new(
            ErrorCode::InvalidInput,
            "invalid file name",
        ));
    }
    if contents.len() > 64 * 1024 * 1024 {
        return Err(CommandError::new(
            ErrorCode::TooLarge,
            "file exceeds the 64 MiB limit",
        ));
    }
    let Some(path) = crate::native_dialog::save_file(&webview.window(), name).await? else {
        return Ok(false);
    };
    tauri::async_runtime::spawn_blocking(move || std::fs::write(path, contents))
        .await
        .map_err(CommandError::join)?
        .map_err(failed(ErrorCode::Storage))?;
    Ok(true)
}

#[tauri::command]
pub(crate) async fn import_backup(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    document: String,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    let parsed = parse_import(&document)?;
    // The restore's own commit tells the window what to query again.
    app.state::<cloud_sync::CloudSync>()
        .restore_document(&app, &parsed)
        .await
        .map(|_| ())
}
