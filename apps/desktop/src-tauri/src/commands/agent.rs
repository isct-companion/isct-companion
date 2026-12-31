//! Settings → AI assistants: the MCP server and who uses it.
use crate::require_local_main;
use crate::{
    agent_clients::{AgentClient, AgentClientStatus, AgentClients},
    agent_server::{AgentAccess, AgentConnection},
    CommandError,
};
use app_core::error::ErrorCode;
use tauri::Manager;

fn access(app: &tauri::AppHandle) -> Result<tauri::State<'_, AgentAccess>, CommandError> {
    app.try_state::<AgentAccess>()
        .ok_or_else(|| CommandError::new(ErrorCode::Unavailable, "the MCP server is not managed"))
}

/// Agent access state for Settings. Reconciles the listener with the stored
/// setting first, so enabling or disabling takes effect immediately.
#[tauri::command]
pub(crate) async fn agent_connection(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<AgentConnection, CommandError> {
    require_local_main(&webview)?;
    Ok(access(&app)?.reconcile().await)
}

async fn clients(
    webview: &tauri::Webview,
    app: tauri::AppHandle,
) -> Result<AgentClients, CommandError> {
    require_local_main(webview)?;
    access(&app)?.clients(app.clone()).await
}

/// The AI assistants on this computer and whether each has the MCP server.
#[tauri::command]
pub(crate) async fn agent_clients(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<Vec<AgentClientStatus>, CommandError> {
    Ok(clients(&webview, app).await?.list().await)
}

/// Gives one assistant the MCP server.
#[tauri::command]
pub(crate) async fn install_agent_client(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    client: AgentClient,
) -> Result<(), CommandError> {
    clients(&webview, app).await?.install(client).await
}

/// Takes the MCP server out of one assistant.
#[tauri::command]
pub(crate) async fn remove_agent_client(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    client: AgentClient,
) -> Result<(), CommandError> {
    clients(&webview, app).await?.remove(client).await
}
