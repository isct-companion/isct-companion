//! Native file dialogs through rfd, parented to the calling window. Not
//! tauri-plugin-dialog: Tauri injects every plugin's init script into the
//! school webviews too, and that plugin's script replaced `window.confirm`
//! with an async function and `window.alert` with an IPC call there, so
//! school pages skipped their confirmations
//! (slotledger approach/desktop-no-plugin-scripts-in-school-views).
use crate::{failed, CommandError};
use app_core::error::ErrorCode;
use rfd::AsyncFileDialog;
use std::future::Future;
use std::path::PathBuf;
use tauri::Window;

/// A folder the person picks; None when they cancel.
pub(crate) async fn pick_folder(
    window: &Window,
    title: &'static str,
) -> Result<Option<PathBuf>, CommandError> {
    show(window, move |dialog| {
        let pending = dialog.set_title(title).pick_folder();
        async move { pending.await.map(|file| file.path().to_owned()) }
    })
    .await
}

/// Where to save `name`, offered with a filter for its extension; None when
/// the person cancels.
pub(crate) async fn save_file(
    window: &Window,
    name: String,
) -> Result<Option<PathBuf>, CommandError> {
    show(window, move |dialog| {
        let dialog = match name.rsplit_once('.') {
            Some((_, extension)) => dialog.add_filter(extension.to_uppercase(), &[extension]),
            None => dialog,
        };
        let pending = dialog.set_file_name(name).save_file();
        async move { pending.await.map(|file| file.path().to_owned()) }
    })
    .await
}

/// Files the person picks in one native dialog, in the order rfd returns them.
pub(crate) async fn pick_files(
    window: &Window,
    title: String,
    extensions: Option<&'static [&'static str]>,
) -> Result<Option<Vec<PathBuf>>, CommandError> {
    show(window, move |dialog| {
        let dialog = dialog.set_title(&title);
        let dialog = match extensions {
            Some(extensions) => dialog.add_filter(&title, extensions),
            None => dialog,
        };
        let pending = dialog.pick_files();
        async move {
            pending.await.map(|files| {
                files
                    .into_iter()
                    .map(|file| file.path().to_owned())
                    .collect()
            })
        }
    })
    .await
}

/// AppKit dialogs are created on the main thread; the pending dialog is
/// awaited here.
async fn show<F, T>(
    window: &Window,
    open: impl FnOnce(AsyncFileDialog) -> F + Send + 'static,
) -> Result<T, CommandError>
where
    F: Future<Output = T> + Send + 'static,
{
    let (send, receive) = tokio::sync::oneshot::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            let dialog = AsyncFileDialog::new()
                .set_parent(&parent)
                .set_can_create_directories(true);
            let _ = send.send(open(dialog));
        })
        .map_err(failed(ErrorCode::Internal))?;
    let pending = receive.await.map_err(CommandError::join)?;
    Ok(pending.await)
}

/// A blocking error message before any window exists, for a start that
/// cannot go on (another copy of the app holds the data folder).
pub(crate) fn fatal(message: &str) {
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("IsctCompanion")
        .set_description(message)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}
