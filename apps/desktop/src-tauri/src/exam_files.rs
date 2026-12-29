//! System actions for Core's past-exam files. The page never reads one itself.
use crate::{downloads, CommandError};
use app_core::{exam_share::ExamError, files::stored_file};
use std::{collections::HashSet, path::PathBuf, sync::Mutex};
use tauri::{Manager, Webview};

/// The files Core opened for the page, which the shell may open, retain or
/// export.
#[derive(Default)]
pub(crate) struct ExamFiles(Mutex<HashSet<PathBuf>>);

impl ExamFiles {
    pub(crate) fn allow(&self, path: &str) -> Result<(), CommandError> {
        self.0
            .lock()
            .map_err(|_| ExamError::Storage)?
            .insert(PathBuf::from(path));
        Ok(())
    }
}

fn source(webview: &Webview, path: &str) -> Result<PathBuf, CommandError> {
    crate::require_local_main(webview)?;
    let files = webview.app_handle().state::<ExamFiles>();
    if !files
        .0
        .lock()
        .map_err(|_| ExamError::Storage)?
        .contains(&PathBuf::from(path))
    {
        return Err(ExamError::InvalidInput.into());
    }
    let core = crate::core_ports::core(webview.app_handle());
    stored_file(&core.store.paths().root().join("exam-share"), path).map_err(CommandError::from)
}

#[tauri::command]
pub(crate) async fn exam_open_file(
    webview: Webview,
    id: String,
    path: String,
) -> Result<(), CommandError> {
    let source = source(&webview, &path)?;
    let core = crate::core_ports::core(webview.app_handle());
    let named = core.open_exam_named(&id, &source).await?;
    downloads::show_file(webview.app_handle(), &named, false)
}

#[tauri::command]
pub(crate) async fn exam_retain_file(
    webview: Webview,
    id: String,
    path: String,
) -> Result<bool, CommandError> {
    source(&webview, &path)?;
    let core = crate::core_ports::core(webview.app_handle());
    core.retain_open_exam(&id, std::path::Path::new(&path))
        .await
        .map_err(CommandError::from)
}

/// Core names the copy from the document's validated type, not the webview.
#[tauri::command]
pub(crate) async fn exam_save_copy(
    webview: Webview,
    id: String,
    path: String,
) -> Result<downloads::SavedDownload, CommandError> {
    let source = source(&webview, &path)?;
    let core = crate::core_ports::core(webview.app_handle());
    let name = core
        .open_exam_export_name(&id, std::path::Path::new(&path))
        .await?;
    downloads::save_copy(webview.app_handle().clone(), source, name).await
}
