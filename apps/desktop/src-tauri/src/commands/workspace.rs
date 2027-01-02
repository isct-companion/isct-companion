//! The one command that changes the person's data.
use crate::CommandError;
use crate::{core_ports, require_local_main, run_data_command};
use app_core::{
    error::ErrorCode,
    workspace::{WorkspaceCommit, WorkspaceIntent},
};
use serde::Deserialize;

/// Applies one intent and answers what it changed; the window queries again
/// what reads those changes.
#[tauri::command]
pub(crate) async fn commit(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    intent: serde_json::Value,
) -> Result<WorkspaceCommit, CommandError> {
    require_local_main(&webview)?;
    // Read here and not by Tauri, whose refusal of an argument carries no code.
    let intent = WorkspaceIntent::deserialize(intent)
        .map_err(|error| CommandError::new(ErrorCode::InvalidInput, error.to_string()))?;
    let started = std::time::Instant::now();
    let core = core_ports::core(&app);
    let commit =
        run_data_command(move || core.workspace.commit(intent).map_err(CommandError::from)).await?;
    if std::env::var_os("ISCT_TRACE_READS").is_some() {
        log::info!("[native-mutation] persist_ms={}", started.elapsed().as_millis());
    }
    Ok(commit)
}
