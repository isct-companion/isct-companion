//! System notifications: the permission, the reminders Core sends and the
//! shell's own.
use crate::require_local_main;
use crate::{failed, CommandError};
use app_core::{error::ErrorCode, ports::NotificationContent};
use serde::Serialize;
#[cfg(target_os = "windows")]
use tauri::Manager;

/// Whether the system shows this app's notifications.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum NotificationPermission {
    Granted,
    #[cfg(target_os = "macos")]
    Denied,
    /// The person was never asked.
    #[cfg(target_os = "macos")]
    Default,
}

pub(crate) struct DesktopNotifications(pub(crate) tauri::AppHandle);

pub(crate) fn unavailable_reason() -> Option<&'static str> {
    #[cfg(target_os = "macos")]
    {
        (!crate::notifications_macos::available()).then_some(crate::notifications_macos::UNBUNDLED)
    }
    #[cfg(target_os = "windows")]
    {
        None
    }
}

#[tauri::command]
pub(crate) async fn notification_permission(
    webview: tauri::Webview,
) -> Result<NotificationPermission, CommandError> {
    require_local_main(&webview)?;
    #[cfg(target_os = "macos")]
    {
        crate::notifications_macos::permission()
            .await
            .map_err(failed(ErrorCode::Callback))
    }
    #[cfg(target_os = "windows")]
    {
        Ok(NotificationPermission::Granted)
    }
}

#[tauri::command]
pub(crate) fn open_notification_settings(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    use tauri_plugin_opener::OpenerExt;
    #[cfg(target_os = "macos")]
    let url = format!(
        "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={}",
        app.config().identifier
    );
    #[cfg(target_os = "windows")]
    let url = "ms-settings:notifications";
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(failed(ErrorCode::OpenFailed))
}

impl app_core::ports::NotificationSink for DesktopNotifications {
    fn deliver<'a>(
        &'a self,
        item: app_core::ports::NotificationItem,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<(), app_core::ports::NotificationSinkError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let content = NotificationContent::new(item.title, item.body).map_err(|error| {
                app_core::ports::NotificationSinkError::Delivery(error.to_string())
            })?;
            show(&self.0, &content)
                .await
                .map_err(app_core::ports::NotificationSinkError::Delivery)
        })
    }
}

#[cfg(target_os = "macos")]
async fn show(_app: &tauri::AppHandle, content: &NotificationContent) -> Result<(), String> {
    crate::notifications_macos::show(content.title(), content.body()).await
}

#[cfg(target_os = "windows")]
async fn show(app: &tauri::AppHandle, content: &NotificationContent) -> Result<(), String> {
    let app = app.clone();
    let title = content.title().to_owned();
    let body = content.body().to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let activate = app.clone();
        tauri_winrt_notification::Toast::new(&app.config().identifier)
            .title(&title)
            .text1(&body)
            .sound(Some(tauri_winrt_notification::Sound::Default))
            .on_activated(move |_| {
                if let Some(window) = activate.get_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
                Ok(())
            })
            .show()
            .map_err(|error| format!("notification could not be shown: {error}"))
    })
    .await
    .map_err(|error| format!("notification task failed: {error}"))?
}

/// A notification the shell raises itself, for work nobody has a window
/// open on (the campus printer's background delivery, the closed window's
/// one-time background notice). Failures are logged.
pub(crate) async fn show_text(app: &tauri::AppHandle, title: String, body: String) {
    let shown = match NotificationContent::new(title, body) {
        Ok(content) => show(app, &content).await,
        Err(error) => Err(error.to_string()),
    };
    if let Err(error) = shown {
        log::warn!("[notifications] could not show a notification: {error}");
    }
}

#[tauri::command]
pub(crate) async fn notify(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    title: String,
    body: String,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    let content = NotificationContent::new(title, body)?;
    show(&app, &content)
        .await
        .map_err(failed(ErrorCode::Callback))?;
    Ok(true)
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub(crate) async fn request_notification_permission(
    webview: tauri::Webview,
) -> Result<NotificationPermission, CommandError> {
    require_local_main(&webview)?;
    crate::notifications_macos::request_permission()
        .await
        .map_err(failed(ErrorCode::Callback))
}

#[cfg(target_os = "windows")]
#[tauri::command]
pub(crate) fn request_notification_permission(
    webview: tauri::Webview,
) -> Result<NotificationPermission, CommandError> {
    require_local_main(&webview)?;
    // Windows desktop has no per-call consent prompt. Native delivery below
    // returns the actual WinRT error instead of reporting a detached attempt as
    // success; global notification and Focus Assist policy remain user-owned.
    Ok(NotificationPermission::Granted)
}
