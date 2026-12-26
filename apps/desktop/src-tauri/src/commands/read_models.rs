use crate::CommandError;
use crate::{core_ports, require_local_main, run_read_command};

#[tauri::command]
pub(crate) async fn schedule_query(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    queries: Vec<app_core::views::WorkspaceQuery>,
) -> Result<app_core::views::ScheduleQuerySnapshot, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.schedule_query(queries).map_err(CommandError::from)).await
}

#[tauri::command]
pub(crate) async fn finder_query(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    request: app_core::views::FinderRequest,
) -> Result<app_core::views::FinderPage, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.finder_query(request).map_err(CommandError::from)).await
}

#[tauri::command]
pub(crate) async fn required_courses(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    request: app_core::views::RequiredCoursesRequest,
) -> Result<app_core::views::RequiredCourses, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.required_courses(request).map_err(CommandError::from)).await
}

#[tauri::command]
pub(crate) async fn year_plan(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    request: app_core::views::YearPlanRequest,
) -> Result<app_core::views::YearPlan, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.year_plan(request).map_err(CommandError::from)).await
}

#[tauri::command]
pub(crate) async fn year_choices(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    request: app_core::views::YearPlanRequest,
) -> Result<app_core::views::YearChoices, CommandError> {
    require_local_main(&webview)?;
    let core = core_ports::core(&app);
    run_read_command(move || core.year_choices(request).map_err(CommandError::from)).await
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
