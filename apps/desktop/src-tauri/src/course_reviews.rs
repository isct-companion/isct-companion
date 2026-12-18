use crate::{commands::cloud::SystemBrowser, require_local_main, secrets::OsSecretVault, CommandError};
use app_core::{
    course_reviews::{ReviewAction, ReviewAnswer},
    identity::{IdentityAction, IdentityAnswer, IdentitySignIn},
};
use std::sync::Arc;
use tauri::{Manager, Webview};
use tokio_util::sync::CancellationToken;

/// Open Core's anonymous identity and course reviews, with the system
/// browser for the identity's Google sign-in.
pub(crate) fn open(app: &tauri::AppHandle, vault: OsSecretVault) {
    crate::core_ports::core(app).open_course_reviews(
        Arc::new(vault),
        Some(IdentitySignIn {
            browser: Arc::new(SystemBrowser(app.clone())),
        }),
    );
}

/// A sign-in the page closes ends with the command: its token drops.
#[tauri::command]
pub(crate) async fn identity(
    webview: Webview,
    action: IdentityAction,
) -> Result<IdentityAnswer, CommandError> {
    require_local_main(&webview)?;
    let cancel = CancellationToken::new();
    let _guard = cancel.clone().drop_guard();
    let core = crate::core_ports::core(webview.app_handle());
    Ok(core.identity(action, cancel).await?)
}

#[tauri::command]
pub(crate) async fn course_reviews(
    webview: Webview,
    action: ReviewAction,
) -> Result<ReviewAnswer, CommandError> {
    require_local_main(&webview)?;
    let core = crate::core_ports::core(webview.app_handle());
    Ok(core.course_reviews(action).await?)
}
