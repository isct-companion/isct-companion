//! Settings → reset. Core decides what a scope removes; this file lends it
//! the desktop course folder. Core clears the school views' cookies through
//! its web cookie port (`school_cookies`).
use crate::CommandError;
use crate::{cloud_sync, core_ports, require_local_main};
use app_core::plan::{ResetReport, ResetScope};
use tauri::{AppHandle, Manager};

#[tauri::command]
pub(crate) async fn reset(
    webview: tauri::Webview,
    app: AppHandle,
    scope: ResetScope,
) -> Result<ResetReport, CommandError> {
    require_local_main(&webview)?;
    if scope == ResetScope::Everything {
        app.state::<cloud_sync::CloudSync>()
            .prepare_reset(&app)
            .await?;
    }
    core_ports::core(&app)
        .reset(scope)
        .await
        .map_err(CommandError::from)
}

/// What `reset(scope)` would remove now, for the confirmation panel.
#[tauri::command]
pub(crate) async fn reset_preview(
    webview: tauri::Webview,
    app: AppHandle,
    scope: ResetScope,
) -> Result<ResetReport, CommandError> {
    require_local_main(&webview)?;
    core_ports::core(&app)
        .reset_preview(scope)
        .await
        .map_err(CommandError::from)
}
