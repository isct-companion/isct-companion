//! Copies a secret so that clipboard managers and other devices do not keep
//! it, and takes it off the clipboard again once its time is up.
use crate::core_ports::DesktopRuntime;
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[cfg(target_os = "macos")]
use crate::secret_clipboard_macos as native;
#[cfg(target_os = "windows")]
use crate::secret_clipboard_windows as native;

/// Copies `text` for `lifetime`. Whatever the person copies after it stays.
/// Must run on Tauri's async runtime.
pub(crate) fn copy(app: &AppHandle, text: &str, lifetime: Duration) -> Result<(), String> {
    let copied = native::copy(text)?;
    let tasks = app.state::<DesktopRuntime>().tasks();
    let closing = tasks.clone();
    let owned = tasks.spawn(async move {
        // Quitting takes the secret off at once: nothing would later.
        tokio::select! {
            () = tokio::time::sleep(lifetime) => {}
            () = closing.closed() => {}
        }
        if let Err(error) = native::clear(copied) {
            log::error!("[clipboard] a copied secret was not cleared: {error}");
        }
    });
    if !owned {
        native::clear(copied)?;
        return Err("the app is quitting".into());
    }
    Ok(())
}
