use crate::{coded, CommandError};
use crate::{core_ports, require_local_main, run_read_command};

#[tauri::command]
pub(crate) async fn schedule_query(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    queries: Vec<app_core::schedule::WorkspaceQuery>,
) -> Result<app_core::facade::ScheduleQuerySnapshot, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.schedule_query(queries).map_err(coded)).await
}

#[tauri::command]
pub(crate) async fn finder_query(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    request: app_core::course_query::FinderRequest,
) -> Result<app_core::course_query::FinderPage, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.finder_query(request).map_err(coded)).await
}

#[tauri::command]
pub(crate) async fn deadline_courses(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    input: String,
) -> Result<app_core::course_query::DeadlineCourseSearch, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.deadline_courses(input).map_err(coded)).await
}
