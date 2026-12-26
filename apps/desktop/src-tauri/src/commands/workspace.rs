use crate::CommandError;
use crate::{core_ports, require_local_main, run_data_command};
use app_core::workspace::{PlanHistoryState, WorkspaceCommit, WorkspaceIntent};

/// Applies one intent and answers what it changed; the window queries again
/// what reads those changes.
#[tauri::command]
pub(crate) async fn commit(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    intent: WorkspaceIntent,
) -> Result<WorkspaceCommit, CommandError> {
    require_local_main(&webview)?;
    let started = std::time::Instant::now();
    let core = core_ports::core(&app);
    let commit =
        run_data_command(move || core.workspace.commit(intent).map_err(CommandError::from)).await?;
    if std::env::var_os("ISCT_TRACE_READS").is_some() {
        log::info!("[native-mutation] persist_ms={}", started.elapsed().as_millis());
    }
    Ok(commit)
}

/// What Undo and Redo in the planner would act on now. It waits for a commit
/// in progress, so it runs off the main thread like one.
#[tauri::command]
pub(crate) async fn plan_history(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<PlanHistoryState, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_data_command(move || Ok(core.workspace.plan_history())).await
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
