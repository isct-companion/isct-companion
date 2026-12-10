use crate::matrix_ocr;
use crate::require_local_main;
use crate::shell;
use crate::{coded, CommandError};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeCapabilities {
    school_import: bool,
    school_web: bool,
    notifications: bool,
    notification_unavailable_reason: Option<&'static str>,
    background_schedule: bool,
    cloud_sync: bool,
}

/// A still photo is read by the same driver as a camera frame.
#[tauri::command]
pub(crate) async fn recognize_matrix_image(
    webview: tauri::Webview,
    scan: tauri::State<'_, crate::commands::matrix_camera::MatrixScan>,
    image: String,
    on_progress: tauri::ipc::Channel<matrix_ocr::OcrProgress>,
) -> Result<Vec<app_core::matrix_scan::MatrixVote>, CommandError> {
    require_local_main(&webview)?;
    let driver = scan.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Tauri's JSON transport carries base64; OCR owns the size limit.
        matrix_ocr::check_base64_image_len(image.len()).map_err(shell)?;
        let image = STANDARD
            .decode(image)
            .map_err(|_| "Invalid image encoding".to_string())?;
        let scan = driver
            .scan_photo(&image, |completed, total| {
                on_progress
                    .send(matrix_ocr::OcrProgress { completed, total })
                    .is_ok()
            })
            .map_err(coded)?;
        Ok(scan.cells)
    })
    .await
    .map_err(|e| format!("Matrix recognition task failed: {e}"))?
}

#[tauri::command]
pub(crate) fn runtime_capabilities(
    webview: tauri::Webview,
) -> Result<RuntimeCapabilities, CommandError> {
    require_local_main(&webview)?;
    let notification_unavailable_reason = super::notifications::unavailable_reason();
    Ok(RuntimeCapabilities {
        school_import: true,
        school_web: true,
        notifications: notification_unavailable_reason.is_none(),
        notification_unavailable_reason,
        background_schedule: true,
        cloud_sync: true,
    })
}

#[tauri::command]
pub(crate) async fn check_app_update(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<(), CommandError> {
    crate::require_local_main(&webview)?;
    Ok(crate::core_ports::runtime(&app)
        .run(crate::desktop_updates::check(app.clone()))
        .await
        .map_err(coded)??)
}
#[tauri::command]
pub(crate) fn set_app_update_aside(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    version: String,
) -> Result<(), CommandError> {
    crate::require_local_main(&webview)?;
    Ok(crate::desktop_updates::set_aside(&app, version)?)
}
#[tauri::command]
pub(crate) async fn download_app_update(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    version: String,
) -> Result<bool, CommandError> {
    crate::require_local_main(&webview)?;
    Ok(crate::core_ports::runtime(&app)
        .run(crate::desktop_updates::download(app.clone(), version))
        .await
        .map_err(coded)??)
}
#[tauri::command]
pub(crate) fn app_update_state(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<crate::desktop_updates::UpdateStatus, CommandError> {
    crate::require_local_main(&webview)?;
    Ok(crate::desktop_updates::snapshot(&app)?)
}
#[tauri::command]
pub(crate) fn install_app_update(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    version: Option<String>,
) -> Result<(), CommandError> {
    crate::require_local_main(&webview)?;
    Ok(crate::desktop_updates::request_install(
        &app,
        version.as_deref(),
    )?)
}
