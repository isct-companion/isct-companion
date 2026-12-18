use crate::require_local_main;
use crate::{agent_server::AgentConnection, CommandError};
use app_core::error_code::ErrorCode;
use tauri::Manager;

/// Agent access state for Settings. Reconciles the listener with the stored
/// setting first, so enabling or disabling takes effect immediately.
#[tauri::command]
pub(crate) async fn agent_connection(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<AgentConnection, CommandError> {
    require_local_main(&webview)?;
    let access = app
        .try_state::<crate::agent_server::AgentAccess>()
        .ok_or_else(|| {
            CommandError::new(ErrorCode::Unavailable, "the MCP server is not managed")
        })?;
    Ok(access.reconcile().await)
}
