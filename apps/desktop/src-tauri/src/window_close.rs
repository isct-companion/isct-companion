//! Closing the main window: quit, keep running in the background (macOS
//! keeps the Dock icon, Windows a tray icon), or ask with the system's own
//! prompt, which can remember the answer as the `closeWindow` device
//! preference.
use crate::{commands::saved_secrets, core_ports, native_text};
use app_core::workspace::WorkspaceIntent;
use serde_json::Value;
use tauri::{AppHandle, Manager};

#[cfg(target_os = "macos")]
use crate::window_close_macos as platform;
#[cfg(target_os = "windows")]
use crate::window_close_windows as platform;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseAction {
    Quit,
    Background,
}

/// The main window's close button, Cmd-W or Alt-F4.
pub(crate) fn close_requested(window: &tauri::Window, api: &tauri::CloseRequestApi) {
    if window.label() != "main" {
        return;
    }
    let app = window.app_handle();
    let stored = core_ports::core(app)
        .store
        .device_preference("/closeWindow")
        .unwrap_or_else(|error| {
            log::warn!("[window] close preference is unreadable: {error}");
            None
        });
    match stored.as_ref().and_then(Value::as_str) {
        // The last window closing exits through the owned shutdown.
        Some("quit") => {}
        Some("background") => {
            api.prevent_close();
            to_background(app);
        }
        _ => {
            api.prevent_close();
            platform::ask(window, &native_text::current(app).window);
        }
    }
}

/// The prompt's answer; `None` is Cancel, which keeps the window and
/// remembers nothing.
pub(crate) fn answered(app: &AppHandle, action: Option<CloseAction>, remember: bool) {
    let Some(action) = action else { return };
    if remember {
        let stored = match action {
            CloseAction::Quit => "quit",
            CloseAction::Background => "background",
        };
        let workspace = &core_ports::core(app).workspace;
        let saved = workspace.mutate_commit(WorkspaceIntent::UpdateSettings {
            shown: None,
            edited: serde_json::json!({ "closeWindow": stored }),
        });
        if let Err(error) = saved {
            log::warn!("[window] could not remember the close choice: {error}");
        }
    }
    match action {
        CloseAction::Quit => app.exit(0),
        CloseAction::Background => to_background(app),
    }
}

// `get_window`, not `get_webview_window`: once a school view is added as a
// child, tauri no longer counts the main window as a webview window.
fn to_background(app: &AppHandle) {
    if let Some(window) = app.get_window("main") {
        let _ = window.hide();
    }
    // Closing the window reads as being done, so the window that comes back
    // shows no password and asks before it shows one again.
    core_ports::core(app).lock_saved_secrets();
    saved_secrets::hide(app);
    #[cfg(target_os = "windows")]
    platform::show_tray(app);
    say_once_where_it_went(app);
}

/// A window that closes but keeps the app running is easy to take for a quit
/// app, so the first time it happens a notification says where it went.
fn say_once_where_it_went(app: &AppHandle) {
    let core = core_ports::core(app);
    let shown = core
        .store
        .device_preference("/backgroundNoticeShown")
        .unwrap_or_else(|error| {
            log::warn!("[window] background notice state is unreadable: {error}");
            None
        });
    if shown.as_ref().and_then(Value::as_bool) == Some(true) {
        return;
    }
    let saved = core
        .workspace
        .mutate_commit(WorkspaceIntent::UpdateSettings {
            shown: None,
            edited: serde_json::json!({ "backgroundNoticeShown": true }),
        });
    if let Err(error) = saved {
        log::warn!("[window] could not remember the background notice: {error}");
        return;
    }
    let body = native_text::current(app).window.background.to_owned();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        crate::commands::notifications::show_text(&app, "IsctCompanion".into(), body).await;
    });
}

/// Brings the hidden window back: the Dock icon, the tray icon or a second
/// launch.
pub(crate) fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}
