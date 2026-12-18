use crate::CommandError;
use crate::{core_ports, require_local_main, run_read_command};

#[tauri::command]
pub(crate) async fn schedule_query(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    queries: Vec<app_core::schedule::WorkspaceQuery>,
) -> Result<app_core::facade::ScheduleQuerySnapshot, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.schedule_query(queries).map_err(CommandError::from)).await
}

#[tauri::command]
pub(crate) async fn finder_query(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    request: app_core::course_query::FinderRequest,
) -> Result<app_core::course_query::FinderPage, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.finder_query(request).map_err(CommandError::from)).await
}

#[tauri::command]
pub(crate) async fn deadline_courses(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    input: String,
) -> Result<app_core::course_query::DeadlineCourseSearch, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.deadline_courses(input).map_err(CommandError::from)).await
}

/// Builds the course finder in the background, so the first search does
/// not wait for its catalog (`Core::prepare_finder`).
#[tauri::command]
pub(crate) async fn prepare_finder(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.prepare_finder().map_err(CommandError::from)).await
}
