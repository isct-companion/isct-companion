//! Native assignment-workspace commands. Core owns the workspaces, their
//! storage root and archive rules; this adapter adds the desktop openers.

use crate::{failed, CommandError};
use app_core::{
    error::ErrorCode,
    hand_in::{
        CreatedWorkspace, HandInIssues, HandInLimits, HandInView, SubmissionMessages,
        WorkspaceError, WorkspaceInfo, Workspaces,
    },
};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

/// Workspaces under the root Core selected, fixed for this command.
fn service(webview: &tauri::Webview, app: &AppHandle) -> Result<Workspaces, CommandError> {
    crate::require_local_main(webview)?;
    Ok(crate::core_ports::core(app).assignment_workspaces.at()?)
}

async fn run_workspace<T>(
    app: &AppHandle,
    operation: impl FnOnce() -> Result<T, WorkspaceError> + Send + 'static,
) -> Result<T, CommandError>
where
    T: Send + 'static,
{
    crate::core_ports::runtime(app)
        .run(async move {
            Ok(tauri::async_runtime::spawn_blocking(operation)
                .await
                .map_err(CommandError::join)??)
        })
        .await?
}

#[tauri::command]
pub(crate) async fn assignment_workspace(
    webview: tauri::Webview,
    app: AppHandle,
    assignment: String,
) -> Result<HandInView, CommandError> {
    crate::require_local_main(&webview)?;
    let workspaces = crate::core_ports::core(&app).assignment_workspaces.clone();
    run_workspace(&app, move || workspaces.hand_in(&assignment)).await
}

/// What the assignment's folder would send that is over `limits`.
#[tauri::command]
pub(crate) async fn check_hand_in(
    webview: tauri::Webview,
    app: AppHandle,
    assignment: String,
    limits: HandInLimits,
) -> Result<HandInIssues, CommandError> {
    crate::require_local_main(&webview)?;
    let workspaces = crate::core_ports::core(&app).assignment_workspaces.clone();
    run_workspace(&app, move || workspaces.check_hand_in(&assignment, &limits)).await
}

/// Core downloads the attachments, writes `ASSIGNMENT.md` and creates the
/// folder once; attachments it could not fetch come back as `missing`.
#[tauri::command]
pub(crate) async fn create_assignment_workspace(
    webview: tauri::Webview,
    app: AppHandle,
    assignment: String,
) -> Result<CreatedWorkspace, CommandError> {
    crate::require_local_main(&webview)?;
    let workspaces = crate::core_ports::core(&app).assignment_workspaces.clone();
    Ok(crate::core_ports::runtime(&app)
        .run(async move { workspaces.create(&assignment).await })
        .await??)
}

/// `finder`: the workspace in the file manager; `vscode`: the whole folder.
#[tauri::command]
pub(crate) async fn open_workspace(
    webview: tauri::Webview,
    app: AppHandle,
    path: String,
    target: String,
) -> Result<(), CommandError> {
    let service = service(&webview, &app)?;
    let dir = run_workspace(&app, move || service.workspace_path(&path)).await?;
    match target.as_str() {
        "finder" => app.opener().open_path(dir.to_string_lossy(), None::<&str>),
        "vscode" => {
            let url = url::Url::from_directory_path(&dir)
                .map_err(|_| WorkspaceError::Input("Invalid workspace path".into()))?;
            let url = format!("vscode://file{}", url.path().trim_end_matches('/'));
            app.opener().open_url(url, None::<&str>)
        }
        _ => return Err(WorkspaceError::Input("Unknown target".into()).into()),
    }
    .map_err(failed(ErrorCode::OpenFailed))
}

#[tauri::command]
pub(crate) async fn set_workspace_submission(
    webview: tauri::Webview,
    app: AppHandle,
    path: String,
    zip: bool,
    zip_name: String,
) -> Result<WorkspaceInfo, CommandError> {
    let service = service(&webview, &app)?;
    run_workspace(&app, move || service.set_submission(&path, zip, &zip_name)).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SubmissionReady {
    workspace: WorkspaceInfo,
    url: String,
}

#[tauri::command]
#[deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) async fn prepare_workspace_submission(
    webview: tauri::Webview,
    app: AppHandle,
    controller: tauri::State<'_, crate::school_web::SchoolWebController>,
    path: String,
    assignment: String,
    messages: SubmissionMessages,
) -> Result<SubmissionReady, CommandError> {
    crate::require_local_main(&webview)?;
    let service = crate::core_ports::core(&app).assignment_workspaces.clone();
    let (page, prepared) = crate::core_ports::runtime(&app)
        .run(async move {
            tauri::async_runtime::spawn_blocking(move || {
                service.prepare_draft(&assignment, Some(&path))
            })
            .await
            .map_err(CommandError::join)?
            .map_err(CommandError::from)
        })
        .await??;
    let core = crate::core_ports::core(&app);
    let url = app_core::hand_in::prepare_workspace_submission(
        &controller.engine,
        &core.store,
        &page,
        prepared.files,
        messages,
    )?;
    Ok(SubmissionReady { workspace: prepared.info, url })
}

#[tauri::command]
pub(crate) async fn delete_workspace(
    webview: tauri::Webview,
    app: AppHandle,
    path: String,
) -> Result<(), CommandError> {
    let service = service(&webview, &app)?;
    run_workspace(&app, move || service.delete(&path)).await
}

#[tauri::command]
pub(crate) async fn clean_workspaces(
    webview: tauri::Webview,
    app: AppHandle,
) -> Result<usize, CommandError> {
    let service = service(&webview, &app)?;
    run_workspace(&app, move || service.clean()).await
}
