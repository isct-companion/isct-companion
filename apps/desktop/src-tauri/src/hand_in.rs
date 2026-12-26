//! Files dropped on an assignment or chosen for it, on their way into its
//! workspace's `submit/`. Core copies them; the page never names a path.

use crate::{failed, require_local_main, school_web::SchoolWebController, CommandError};
use app_core::{
    error::ErrorCode,
    hand_in::{CreatedWorkspace, HandInLimits},
};
use std::{path::PathBuf, sync::Mutex};
use tauri::{AppHandle, DragDropEvent, Manager, State, Webview, WebviewEvent};

/// What the last drop on the main window held, until an assignment takes it.
#[derive(Default)]
pub(crate) struct Dropped(Mutex<Vec<PathBuf>>);

/// A window that can hold several webviews gets its drops as webview events.
pub(crate) fn remember_drop(webview: &Webview, event: &WebviewEvent) {
    if let WebviewEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
        if let Ok(mut dropped) = webview.state::<Dropped>().0.lock() {
            dropped.clone_from(paths);
        }
    }
}

#[tauri::command]
pub(crate) async fn hand_in_limits(
    webview: Webview,
    app: AppHandle,
    controller: State<'_, SchoolWebController>,
    assignment: String,
) -> Result<HandInLimits, CommandError> {
    require_local_main(&webview)?;
    let core = crate::core_ports::core(&app);
    let engine = controller.engine.clone();
    Ok(crate::core_ports::runtime(&app)
        .run(async move { core.hand_in_limits(&engine, &assignment).await })
        .await??)
}

async fn add(
    app: &AppHandle,
    assignment: String,
    files: Vec<PathBuf>,
) -> Result<CreatedWorkspace, CommandError> {
    let workspaces = crate::core_ports::core(app).assignment_workspaces.clone();
    Ok(crate::core_ports::runtime(app)
        .run(async move { workspaces.add_files(&assignment, files).await })
        .await??)
}

#[tauri::command]
pub(crate) async fn pick_hand_in_files(
    webview: Webview,
    app: AppHandle,
    assignment: String,
    title: String,
) -> Result<Option<CreatedWorkspace>, CommandError> {
    require_local_main(&webview)?;
    match crate::native_dialog::pick_files(&webview.window(), title, None).await? {
        Some(files) => add(&app, assignment, files).await.map(Some),
        None => Ok(None),
    }
}

#[tauri::command]
pub(crate) async fn drop_hand_in_files(
    webview: Webview,
    app: AppHandle,
    dropped: State<'_, Dropped>,
    assignment: String,
) -> Result<CreatedWorkspace, CommandError> {
    require_local_main(&webview)?;
    let files = dropped
        .0
        .lock()
        .map(|mut files| std::mem::take(&mut *files))
        .map_err(failed(ErrorCode::Storage))?;
    add(&app, assignment, files).await
}
