//! Files dropped on an assignment or chosen for it, on their way to its LMS
//! draft. Core reads them where they are; the page never names a path.

use crate::{failed, require_local_main, school_web::SchoolWebController, CommandError};
use app_core::{
    error::ErrorCode,
    hand_in::{self, HandInLimits, SubmissionError, SubmissionMessages},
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

/// Queues the files for the assignment's draft; answers the page to open.
async fn prepare(
    app: &AppHandle,
    controller: &SchoolWebController,
    assignment: String,
    paths: Vec<PathBuf>,
    messages: SubmissionMessages,
) -> Result<String, CommandError> {
    let files = paths
        .into_iter()
        .map(|path| {
            let name = path.file_name().ok_or(SubmissionError::FilesOnly)?;
            let name = name.to_string_lossy().into_owned();
            Ok((path, name))
        })
        .collect::<Result<Vec<_>, SubmissionError>>()?;
    let core = crate::core_ports::core(app);
    let engine = controller.engine.clone();
    let upload = tauri::async_runtime::spawn_blocking(move || {
        hand_in::prepare_assignment_submission(&engine, &core.store, &assignment, files, messages)
    })
    .await
    .map_err(CommandError::join)??;
    Ok(upload.url)
}

#[tauri::command]
pub(crate) async fn pick_hand_in_files(
    webview: Webview,
    app: AppHandle,
    controller: State<'_, SchoolWebController>,
    assignment: String,
    title: String,
    messages: SubmissionMessages,
) -> Result<Option<String>, CommandError> {
    require_local_main(&webview)?;
    match crate::native_dialog::pick_files(&webview.window(), title, None).await? {
        Some(paths) => prepare(&app, &controller, assignment, paths, messages)
            .await
            .map(Some),
        None => Ok(None),
    }
}

#[tauri::command]
pub(crate) async fn drop_hand_in_files(
    webview: Webview,
    app: AppHandle,
    controller: State<'_, SchoolWebController>,
    dropped: State<'_, Dropped>,
    assignment: String,
    messages: SubmissionMessages,
) -> Result<String, CommandError> {
    require_local_main(&webview)?;
    let paths = dropped
        .0
        .lock()
        .map(|mut paths| std::mem::take(&mut *paths))
        .map_err(failed(ErrorCode::Storage))?;
    prepare(&app, &controller, assignment, paths, messages).await
}
