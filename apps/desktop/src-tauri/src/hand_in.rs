//! Direct desktop hand-in: native file picking and chunked staging of dropped
//! files for an assignment's LMS draft area. Files never carry paths across
//! IPC, are stored under their numeric index rather than their original name,
//! and are never logged by name.

use crate::{failed, require_local_main, CommandError};
use app_core::{
    error::ErrorCode,
    hand_in::{self, HandInLimits, SubmissionError, SubmissionMessages},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Manager, State, Webview};
use uuid::Uuid;

const CACHE_DIR: &str = "hand-in";

fn cache_root(app: &AppHandle) -> Result<PathBuf, CommandError> {
    app.path()
        .app_cache_dir()
        .map(|dir| dir.join(CACHE_DIR))
        .map_err(failed(ErrorCode::Storage))
}

/// Owns a staged copy's directory and removes it when the last handle drops.
struct CopyDir(PathBuf);

impl Drop for CopyDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StagedFile {
    pub(crate) name: String,
    pub(crate) bytes: u64,
    #[serde(skip)]
    written: u64,
}

pub(crate) struct Staging {
    dir: CopyDir,
    files: Vec<StagedFile>,
}

/// Tracks in-flight staged copies under a per-process subdirectory so startup
/// cleanup can remove every other entry without racing new copies.
#[derive(Clone)]
pub(crate) struct HandInCopies {
    session: String,
    copies: Arc<Mutex<HashMap<String, Arc<Mutex<Staging>>>>>,
}

impl Default for HandInCopies {
    fn default() -> Self {
        Self {
            session: Uuid::new_v4().to_string(),
            copies: Arc::default(),
        }
    }
}

struct ReadyHandIn {
    staging: Arc<Mutex<Staging>>,
    paths: Vec<(PathBuf, String)>,
}

#[derive(Serialize)]
pub(crate) struct PreparedHandIn {
    id: String,
    url: String,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl HandInCopies {
    fn begin(&self, root: &Path, files: Vec<StagedFile>) -> Result<String, CommandError> {
        if files.is_empty() {
            return Err(CommandError::new(
                ErrorCode::InvalidInput,
                "No files selected.",
            ));
        }
        let id = Uuid::new_v4().to_string();
        let path = root.join(&self.session).join(&id);
        let created = (|| -> std::io::Result<()> {
            fs::create_dir_all(root.join(&self.session))?;
            fs::create_dir(&path)?;
            for (index, file) in files.iter().enumerate() {
                if file.bytes == 0 {
                    OpenOptions::new()
                        .create_new(true)
                        .write(true)
                        .open(path.join(index.to_string()))?;
                }
            }
            Ok(())
        })();
        if let Err(error) = created {
            let _ = fs::remove_dir_all(&path);
            return Err(CommandError::new(ErrorCode::Storage, error));
        }
        let staging = Arc::new(Mutex::new(Staging {
            dir: CopyDir(path),
            files,
        }));
        lock(&self.copies).insert(id.clone(), staging);
        Ok(id)
    }

    fn append(
        &self,
        id: &str,
        index: usize,
        offset: u64,
        bytes: &[u8],
    ) -> Result<(), CommandError> {
        let staging = lock(&self.copies)
            .get(id)
            .cloned()
            .ok_or_else(|| CommandError::new(ErrorCode::InvalidInput, "Unknown hand-in copy."))?;
        let mut staging = lock(&staging);
        let path = staging.dir.0.join(index.to_string());
        let file = staging
            .files
            .get_mut(index)
            .ok_or_else(|| CommandError::new(ErrorCode::InvalidInput, "Unknown file index."))?;
        if offset != file.written {
            return Err(CommandError::new(
                ErrorCode::InvalidInput,
                "Chunk offset does not match bytes written.",
            ));
        }
        let next = offset
            .checked_add(bytes.len() as u64)
            .filter(|&end| end <= file.bytes)
            .ok_or_else(|| {
                CommandError::new(ErrorCode::InvalidInput, "Chunk exceeds declared file size.")
            })?;
        if !bytes.is_empty() {
            let mut target = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .map_err(failed(ErrorCode::Storage))?;
            target
                .write_all(bytes)
                .map_err(failed(ErrorCode::Storage))?;
        }
        file.written = next;
        Ok(())
    }

    fn take_ready(&self, id: &str) -> Result<ReadyHandIn, CommandError> {
        let staging = lock(&self.copies)
            .remove(id)
            .ok_or_else(|| CommandError::new(ErrorCode::InvalidInput, "Unknown hand-in copy."))?;
        let paths = {
            let guard = lock(&staging);
            if guard.files.iter().any(|file| file.written != file.bytes) {
                return Err(CommandError::new(
                    ErrorCode::InvalidInput,
                    "Hand-in copy is incomplete.",
                ));
            }
            guard
                .files
                .iter()
                .enumerate()
                .map(|(index, file)| (guard.dir.0.join(index.to_string()), file.name.clone()))
                .collect()
        };
        Ok(ReadyHandIn { staging, paths })
    }

    fn discard(&self, id: &str) {
        let removed = { lock(&self.copies).remove(id) };
        drop(removed);
    }

    fn sweep_dir(&self, root: &Path) {
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy() == self.session {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// Removes staged hand-in directories left behind by previous processes, once
/// at startup off the main thread.
pub(crate) fn sweep_leftovers(app: &AppHandle) {
    let Ok(root) = cache_root(app) else {
        return;
    };
    let copies = app.state::<HandInCopies>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || copies.sweep_dir(&root));
}

struct ChunkHeader {
    id: String,
    index: usize,
    offset: u64,
}

fn chunk_request<'a>(
    request: &'a tauri::ipc::Request<'_>,
) -> Result<(ChunkHeader, &'a [u8]), CommandError> {
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| CommandError::new(ErrorCode::InvalidInput, format!("Missing {name}.")))
    };
    let id = header("x-hand-in-id")?.to_owned();
    let index = header("x-hand-in-index")?
        .parse::<usize>()
        .map_err(failed(ErrorCode::InvalidInput))?;
    let offset = header("x-hand-in-offset")?
        .parse::<u64>()
        .map_err(failed(ErrorCode::InvalidInput))?;
    let tauri::ipc::InvokeBody::Raw(body) = request.body() else {
        return Err(CommandError::new(
            ErrorCode::InvalidInput,
            "Expected raw file bytes.",
        ));
    };
    Ok((ChunkHeader { id, index, offset }, body))
}

#[tauri::command]
pub(crate) async fn hand_in_limits(
    webview: Webview,
    app: AppHandle,
    controller: State<'_, crate::school_web::SchoolWebController>,
    assignment: String,
) -> Result<HandInLimits, CommandError> {
    require_local_main(&webview)?;
    let core = crate::core_ports::core(&app);
    let engine = controller.engine.clone();
    Ok(crate::core_ports::runtime(&app)
        .run(async move { core.hand_in_limits(&engine, &assignment).await })
        .await??)
}

async fn queue_submission(
    app: &AppHandle,
    controller: &crate::school_web::SchoolWebController,
    assignment: String,
    files: Vec<(PathBuf, String)>,
    messages: SubmissionMessages,
) -> Result<app_core::hand_in::DraftUpload, CommandError> {
    let core = crate::core_ports::core(app);
    let engine = controller.engine.clone();
    crate::core_ports::runtime(app)
        .run(async move {
            tauri::async_runtime::spawn_blocking(move || {
                hand_in::prepare_assignment_submission(
                    &engine,
                    &core.store,
                    &assignment,
                    files,
                    messages,
                )
            })
            .await
            .map_err(CommandError::join)?
            .map_err(CommandError::from)
        })
        .await?
}

#[tauri::command]
pub(crate) async fn pick_hand_in_files(
    webview: Webview,
    app: AppHandle,
    controller: State<'_, crate::school_web::SchoolWebController>,
    assignment: String,
    title: String,
    messages: SubmissionMessages,
) -> Result<Option<PreparedHandIn>, CommandError> {
    require_local_main(&webview)?;
    let Some(paths) = crate::native_dialog::pick_files(&webview.window(), title, None).await?
    else {
        return Ok(None);
    };
    let files = paths
        .into_iter()
        .map(|path| {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .ok_or(SubmissionError::FilesOnly)?;
            Ok((path, name))
        })
        .collect::<Result<Vec<_>, SubmissionError>>()?;
    let upload = queue_submission(&app, &controller, assignment, files, messages).await?;
    Ok(Some(PreparedHandIn {
        id: upload.id,
        url: upload.url,
    }))
}

#[tauri::command]
pub(crate) async fn begin_hand_in(
    webview: Webview,
    app: AppHandle,
    copies: State<'_, HandInCopies>,
    files: Vec<StagedFile>,
) -> Result<String, CommandError> {
    require_local_main(&webview)?;
    let root = cache_root(&app)?;
    let copies = copies.inner().clone();
    tauri::async_runtime::spawn_blocking(move || copies.begin(&root, files))
        .await
        .map_err(CommandError::join)?
}

#[tauri::command]
pub(crate) async fn append_hand_in(
    webview: Webview,
    copies: State<'_, HandInCopies>,
    request: tauri::ipc::Request<'_>,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    let (header, body) = chunk_request(&request)?;
    let body = body.to_vec();
    let copies = copies.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        copies.append(&header.id, header.index, header.offset, &body)
    })
    .await
    .map_err(CommandError::join)?
}

#[tauri::command]
pub(crate) async fn finish_hand_in(
    webview: Webview,
    app: AppHandle,
    controller: State<'_, crate::school_web::SchoolWebController>,
    copies: State<'_, HandInCopies>,
    id: String,
    assignment: String,
    messages: SubmissionMessages,
) -> Result<PreparedHandIn, CommandError> {
    require_local_main(&webview)?;
    let copies = copies.inner().clone();
    let ready = tauri::async_runtime::spawn_blocking(move || copies.take_ready(&id))
        .await
        .map_err(CommandError::join)??;
    let upload = match queue_submission(&app, &controller, assignment, ready.paths, messages).await
    {
        Ok(upload) => upload,
        Err(error) => {
            let _ = tauri::async_runtime::spawn_blocking(move || drop(ready.staging)).await;
            return Err(error);
        }
    };
    let prepared = PreparedHandIn {
        id: upload.id.clone(),
        url: upload.url.clone(),
    };
    // Keep the staged directory alive until Core finishes reading it, then
    // remove it on a blocking thread whatever the outcome.
    tauri::async_runtime::spawn(async move {
        let _ = upload.uploaded().await;
        let _ = tauri::async_runtime::spawn_blocking(move || drop(ready.staging)).await;
    });
    Ok(prepared)
}

#[tauri::command]
pub(crate) fn cancel_hand_in(
    webview: Webview,
    controller: State<'_, crate::school_web::SchoolWebController>,
    id: String,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    controller.engine.cancel_submission(&id);
    Ok(())
}

#[tauri::command]
pub(crate) async fn discard_hand_in(
    webview: Webview,
    copies: State<'_, HandInCopies>,
    id: String,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    let copies = copies.inner().clone();
    tauri::async_runtime::spawn_blocking(move || copies.discard(&id))
        .await
        .map_err(CommandError::join)?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/hand_in.rs"]
mod tests;
