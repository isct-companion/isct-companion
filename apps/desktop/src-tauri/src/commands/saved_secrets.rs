//! Showing and copying saved secrets. Core reads one only after the device
//! check, so each command may wait on the system's prompt.
use crate::{coded, core_ports, require_local_main, secret_clipboard, CommandError};
use app_core::saved_secrets::{SavedSecret, COPIED_SECRET_SECONDS};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::Emitter;

const COPIED: Duration = Duration::from_secs(COPIED_SECRET_SECONDS as u64);

fn copy(app: &tauri::AppHandle, text: &str, lifetime: Duration) -> Result<(), CommandError> {
    secret_clipboard::copy(app, text, lifetime).map_err(|error| {
        log::error!("[clipboard] {error}");
        "settings.otp.copyFailed".to_string().into()
    })
}

async fn read(app: &tauri::AppHandle, secret: SavedSecret) -> Result<String, CommandError> {
    core_ports::core(app)
        .read_saved_secret(secret)
        .await
        .map_err(coded)
}

/// Has the page hide the secrets it shows. A hidden or minimized window does
/// not reliably report itself hidden to the page, WebView2's least of all.
pub(crate) fn hide(app: &tauri::AppHandle) {
    if let Err(error) = app.emit_to("main", "saved-secrets-hidden", ()) {
        log::error!("[secrets] the page was not told to hide them: {error}");
    }
}

/// A secret on its way to the page. The development recorder
/// (interaction-trace.ts) keeps no value whose key says `secret`, so it
/// travels under that key, here and in `copy_shown_secret`.
#[derive(serde::Serialize)]
pub(crate) struct ShownSecret {
    secret: String,
}

/// The secret for the page to show until it is hidden again.
#[tauri::command]
pub(crate) async fn read_saved_secret(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    secret: SavedSecret,
) -> Result<ShownSecret, CommandError> {
    require_local_main(&webview)?;
    let secret = read(&app, secret).await?;
    Ok(ShownSecret { secret })
}

/// Copies the secret without passing it through the page.
#[tauri::command]
pub(crate) async fn copy_saved_secret(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    secret: SavedSecret,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    let text = read(&app, secret).await?;
    copy(&app, &text, COPIED)
}

/// Copies what the page already shows: a secret the person revealed, or the
/// current code, which leaves the clipboard when it expires (`expires_at`,
/// in Unix seconds).
#[tauri::command]
pub(crate) async fn copy_shown_secret(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    secret: String,
    expires_at: Option<u64>,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    let lifetime = match expires_at {
        Some(at) => (UNIX_EPOCH + Duration::from_secs(at))
            .duration_since(SystemTime::now())
            .unwrap_or_default(),
        None => COPIED,
    };
    copy(&app, &secret, lifetime)
}

/// Copies the OTP setup being typed, once Core accepts it as one.
#[tauri::command]
pub(crate) async fn copy_otp_draft(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    otp_setup: String,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    let text = app_core::school_auth::otp_draft_text(&otp_setup).map_err(coded)?;
    copy(&app, &text, COPIED)
}
