use crate::CommandError;
use crate::{core_ports, require_local_main, run_data_command};
use app_core::workspace::{WorkspaceCommit, WorkspaceIntent};

/// Applies one intent and answers what it changed; the window queries again
/// what reads those changes.
#[tauri::command]
pub(crate) async fn mutate_workspace(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    intent: WorkspaceIntent,
) -> Result<WorkspaceCommit, CommandError> {
    require_local_main(&webview)?;
    let started = std::time::Instant::now();
    let core = core_ports::core(&app);
    let commit = run_data_command(move || {
        core.workspace
            .mutate_commit(intent)
            .map_err(CommandError::from)
    })
    .await?;
    if std::env::var_os("ISCT_TRACE_READS").is_some() {
        log::info!(
            "[native-mutation] persist_ms={}",
            started.elapsed().as_millis()
        );
    }
    Ok(commit)
}

#[tauri::command]
pub(crate) async fn run_scheduled_task(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    id: String,
) -> Result<String, CommandError> {
    require_local_main(&webview)?;
    core_ports::core(&app)
        .run_scheduled(id)
        .await?
        .map_err(CommandError::from)
}
