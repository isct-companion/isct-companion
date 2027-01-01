//! The application log, the feedback form and the project's pages.
use crate::{failed, require_local_main, CommandError};
use app_core::error::ErrorCode;

struct LogSubscription {
    _stop: tokio_util::sync::DropGuard,
}
impl tauri::Resource for LogSubscription {}

#[tauri::command]
pub(crate) fn watch_application_logs(
    webview: tauri::Webview,
    updates: tauri::ipc::Channel<app_core::process::diagnostics::LogSnapshot>,
) -> Result<u32, CommandError> {
    use app_core::process::diagnostics::{log_changes, snapshot};
    use tauri::Manager;
    require_local_main(&webview)?;
    let mut changes = log_changes();
    let first = snapshot(None)?;
    let mut cursor = first.cursor;
    updates.send(first).map_err(failed(ErrorCode::Internal))?;
    let stop = tokio_util::sync::CancellationToken::new();
    let id = webview
        .resources_table()
        .add(LogSubscription { _stop: stop.clone().drop_guard() });
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::select! {
                _ = stop.cancelled() => break,
                change = changes.changed() => if change.is_err() { break; },
            }
            let Ok(next) = snapshot(Some(cursor)) else {
                break;
            };
            if next.cursor != cursor {
                cursor = next.cursor;
                if updates.send(next).is_err() {
                    break;
                }
            }
        }
    });
    Ok(id)
}

#[cfg(target_os = "macos")]
fn os_version() -> String {
    let v = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    format!("macOS {}.{}.{}", v.majorVersion, v.minorVersion, v.patchVersion)
}

#[cfg(target_os = "windows")]
fn os_version() -> String {
    let v = windows_version::OsVersion::current();
    format!("Windows {}.{}.{}", v.major, v.minor, v.build)
}

/// The system this build runs on, as the log and the feedback form name it.
fn device() -> String {
    format!("{} · {}", os_version(), std::env::consts::ARCH)
}

fn application_logs_text(app: &tauri::AppHandle) -> Result<String, CommandError> {
    let about = format!("IsctCompanion {} · {}", app.package_info().version, device());
    app_core::process::diagnostics::export_text(&about).map_err(CommandError::from)
}

/// Opens the feedback form for `topic` in the system browser, this build filled
/// in, in the UI `language` the page shows.
#[tauri::command]
pub(crate) fn open_feedback_form(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    topic: app_core::about::feedback::Topic,
    language: String,
) -> Result<(), CommandError> {
    use tauri_plugin_opener::OpenerExt;
    require_local_main(&webview)?;
    let url = app_core::about::feedback::form_url(
        topic,
        &app.package_info().version.to_string(),
        &device(),
        &language,
    );
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(failed(ErrorCode::OpenFailed))
}

/// Opens one of the project's pages (Core's list) in the system browser.
#[tauri::command]
pub(crate) fn open_project_link(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    link: app_core::about::ProjectLink,
) -> Result<(), CommandError> {
    use tauri_plugin_opener::OpenerExt;
    require_local_main(&webview)?;
    app.opener()
        .open_url(link.url(), None::<&str>)
        .map_err(failed(ErrorCode::OpenFailed))
}

/// The system this build runs on, for the About page's technical details.
#[tauri::command]
pub(crate) fn device_description(webview: tauri::Webview) -> Result<String, CommandError> {
    require_local_main(&webview)?;
    Ok(device())
}

/// The retained log as text, for the Save dialog.
#[tauri::command]
pub(crate) fn export_application_logs(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<String, CommandError> {
    require_local_main(&webview)?;
    application_logs_text(&app)
}

/// Writes from the shell: after an awaited IPC call WebKit no longer treats
/// `navigator.clipboard.writeText` as part of the click and may reject it.
#[tauri::command]
pub(crate) fn copy_application_logs(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<bool, CommandError> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    require_local_main(&webview)?;
    app.clipboard()
        .write_text(application_logs_text(&app)?)
        .map_err(failed(ErrorCode::CopyFailed))?;
    Ok(true)
}

#[tauri::command]
pub(crate) fn application_error(
    webview: tauri::Webview,
    message: String,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    let message: String = message.chars().take(2048).collect();
    app_core::process::diagnostics::report("frontend", &message);
    Ok(())
}
